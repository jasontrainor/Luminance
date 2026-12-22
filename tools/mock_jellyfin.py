#!/usr/bin/env python3
"""A tiny fake Jellyfin server for developing and screenshot-testing the desktop app
without a real server or credentials.

    python3 -I tools/mock_jellyfin.py --video /path/to/any/video.mkv [--port 8097]

It serves two libraries (Movies, Shows) of made-up titles, artwork cut from frames of
--video (via ffmpeg, into a temp dir), and streams --video for every playable item, with
Range support so seeking works. Any username/password signs in. Quick Connect is off.
Media segments: every episode has an intro from 5 s to 25 s.
"""

import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import tempfile
import struct
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

SERVER_ID = "mockserver0000000000000000000001"
USER_ID = "mockuser00000000000000000000001"
TICKS = 10_000_000

ITEMS = {}  # id -> dict (Jellyfin BaseItemDto subset, PascalCase)
CHILDREN = {}  # parent id -> [ids]
FRAMES = []  # list of (poster_path, backdrop_path, thumb_path)
VIDEO = None
CAST_AFTER = None
DOWNLOADED_SUBS = {}
SOCKETS = []  # send functions of open /socket connections
GROUP = {}    # the SyncPlay group, when there is one
# The signed-in user's own account (Settings → Account).
ME = {"Name": "tester", "Password": "", "Image": None}
# Studios for films and networks for shows: real names (logos online) and one made up.
MOVIE_STUDIOS = ["Warner Bros. Pictures", "A24", "Beaver Lodge Films"]
# (show, season, episode) -> (title, story or None, first aired)
THEMED = {
    (0, 1, 5): ("A Very Beaver Christmas", "Norb and Dag build a dam for Santa.", "1998-12-18"),
    (1, 2, 4): ("The Holiday Party", None, "1999-12-20"),
    (2, 1, 3): ("Pilot Part 3", "Everyone dresses up for Halloween and the lodge gets haunted.", "2000-10-30"),
    (1, 1, 6): ("Summer Holiday", "They go on holiday to the lake.", "1999-07-04"),
    (0, 2, 6): ("The Wedding", "Dag is best man at a river wedding.", "1999-05-01"),
}
NETWORKS = ["HBO", "AMC", "Netflix"]


def studio_ref(name):
    return {"Name": name, "Id": nid("studio", name)}


def build_studios():
    for n, name in enumerate(MOVIE_STUDIOS + NETWORKS):
        # A24 has a picture on the server; the others rely on the online logos.
        tags = {"Thumb": "t3"} if name == "A24" else {}
        add({"Id": nid("studio", name), "Name": name, "Type": "Studio", "IsFolder": False, "ImageTags": tags})


def push(obj):
    for send in list(SOCKETS):
        try:
            send(obj)
        except OSError:
            SOCKETS.remove(send)


def sync_cmd(command, ticks):
    import time
    when = iso(time.time() + 0.5)
    push({"MessageType": "SyncPlayCommand", "Data": {"GroupId": GROUP.get("id"), "PlaylistItemId": GROUP.get("entry", ""),
          "When": when, "PositionTicks": int(ticks), "Command": command, "EmittedAt": iso(time.time())}})
    print("SYNC push", command, int(ticks) // TICKS, flush=True)  # item id -> [(language, name)] "downloaded" through remote subtitle search  # seconds after a /socket connect to send a Play command
RUNTIME = 661.0


def nid(*parts):
    return hashlib.md5("/".join(parts).encode()).hexdigest()


def add(item, parent=None):
    ITEMS[item["Id"]] = item
    if parent:
        CHILDREN.setdefault(parent, []).append(item["Id"])
    return item


def image_tags(i):
    return {"Primary": f"p{i}", "Thumb": f"t{i}"}


def person(name, kind, role, img):
    pid = nid("person", name)
    if pid not in ITEMS:
        add({"Id": pid, "Name": name, "Type": "Person", "ImageTags": {"Primary": f"p{img}"},
             "Overview": f"{name} is a beaver of the screen."})
    d = {"Name": name, "Id": pid, "Type": kind, "PrimaryImageTag": f"p{img}"}
    if role:
        d["Role"] = role
    return d


def iso(t):
    import datetime
    return datetime.datetime.fromtimestamp(t, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.0000000Z")


def programs(channel_id, n=8):
    """Half-hour programmes from the one on now."""
    import time
    start = int(time.time()) // 1800 * 1800
    names = ["Beaver News", "Dam Builders", "Pond Watch", "Night Swim", "Timber Talk", "Lodge Cooking"]
    return [{"Id": nid("prog", channel_id, str(k)), "Name": names[(k + len(channel_id)) % len(names)], "Type": "Program",
             "ChannelId": channel_id, "StartDate": iso(start + k * 1800), "EndDate": iso(start + (k + 1) * 1800),
             "Overview": "A programme about beavers."} for k in range(n)]


def build_live_tv():
    for n, name in enumerate(["Beaver One", "Pond TV", "Lodge Channel"]):
        cid = nid("channel", name)
        add({"Id": cid, "Name": name, "Type": "TvChannel", "ChannelNumber": str(n + 1), "MediaType": "Video",
             "IsFolder": False, "ImageTags": {"Primary": f"p{n}"}})
    add({"Id": nid("rec", "1"), "Name": "Beaver News (recorded)", "Type": "Recording", "MediaType": "Video",
         "IsFolder": False, "ImageTags": {"Primary": "p4"}, "RunTimeTicks": int(RUNTIME * TICKS)})


def build_library():
    movies = add({"Id": nid("lib", "movies"), "Name": "Movies", "Type": "CollectionFolder",
                  "CollectionType": "movies", "IsFolder": True, "ImageTags": {}})
    shows = add({"Id": nid("lib", "shows"), "Name": "Shows", "Type": "CollectionFolder",
                 "CollectionType": "tvshows", "IsFolder": True, "ImageTags": {}})
    titles = [
        ("The Long Dam Summer", 2019, 6.9, "PG", "Two brothers spend a summer rebuilding the dam their father left them."),
        ("River of Twigs", 2021, 7.4, "G", "A tiny engineer takes on the biggest flood the valley has seen. "
         "When the spring melt arrives three weeks early, the beavers of Lower Creek have one night to save the "
         "lodge, the orchard and the old mill. Nobody believes the youngest builder's plan, so she sets out alone "
         "with a borrowed saw, a map drawn on bark and a very nervous otter, and finds that the river has plans of "
         "its own. A long synopsis, so the home screen has to cope with one."),
        ("Night at the Lodge", 2017, 6.2, "PG-13", "Strange noises keep the whole pond awake."),
        ("Paddle Hard", 2023, 7.9, "M", "A rafting race with everything on the line."),
        ("Woodland Detectives", 2015, 7.1, "PG", "Someone has been stealing acorns, and the detectives are on the case."),
        ("Pond Life", 2012, 6.5, "G", "A year in the life of the busiest pond in the forest."),
    ]
    for n, (name, year, rating, cert, overview) in enumerate(titles):
        add({
            "Id": nid("movie", name), "Name": name, "Type": "Movie", "ProductionYear": year,
            "CommunityRating": rating, "OfficialRating": cert, "Overview": overview,
            "RunTimeTicks": int(RUNTIME * TICKS), "Genres": ["Comedy", "Family"],
            "Taglines": ["Every dam thing counts."] if n == 0 else [],
            "ImageTags": image_tags(n), "BackdropImageTags": [f"b{n}"], "IsFolder": False,
            "MediaType": "Video", "DateCreated": f"2026-12-{10 + n:02d}T00:00:00Z",
            "People": [person("Ada Beaver", "Actor", "Norb", 3), person("Bo Beaver", "Actor", "Dag", 7),
                       person("Cee Director", "Director", None, 9)],
            "Studios": [studio_ref(MOVIE_STUDIOS[n % 3])],
            "LocalTrailerCount": 1 if n == 0 else 0, "SpecialFeatureCount": 2 if n == 0 else 0,
            "RemoteTrailers": [{"Url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "Name": "Official trailer"}] if n == 0 else [],
            "UserData": {"Played": n == 5, "PlaybackPositionTicks": int(200 * TICKS) if n == 1 else 0,
                         "PlayedPercentage": 30.0 if n == 1 else None, "IsFavorite": n == 2,
                         "LastPlayedDate": "2026-12-01T20:00:00Z" if n == 5 else None},
        }, movies["Id"])
    shows_data = [("The Angry Beavers", 1997, 7.6, "TV-Y7", "Two beaver brothers leave home and set up a bachelor pad in the woods."),
                  ("Lodge Life", 2020, 7.0, "TV-G", "Life, chores and chaos in the biggest lodge on the river."),
                  ("Timber!", 2024, 8.1, "TV-PG", "A crew of lumberjack beavers race the seasons.")]
    for s_n, (name, year, rating, cert, overview) in enumerate(shows_data):
        sid = nid("series", name)
        add({"Id": sid, "Name": name, "Type": "Series", "ProductionYear": year, "CommunityRating": rating,
             "People": [person("Ada Beaver", "Actor", "Norb", 3), person("Bo Beaver", "Actor", "Dag", 7)],
             "ProviderIds": {"Imdb": f"tt01151{s_n:02d}"}, "Studios": [studio_ref(NETWORKS[s_n % 3])],
             "ExternalUrls": [{"Name": "IMDb", "Url": f"https://www.imdb.com/title/tt01151{s_n:02d}"}],
             "OfficialRating": cert, "Overview": overview, "Genres": ["Animation", "Comedy"], "Status": "Ended" if s_n == 0 else "Continuing",
             "ImageTags": image_tags(s_n + 6), "BackdropImageTags": [f"b{s_n + 6}"], "IsFolder": True, "ChildCount": 2,
             "UserData": {"UnplayedItemCount": 9 - 3 * s_n, "Played": False}, "DateCreated": f"2026-12-0{s_n + 1}T00:00:00Z"},
            shows["Id"])
        for season in (1, 2):
            se_id = nid("season", name, str(season))
            add({"Id": se_id, "Name": f"Season {season}", "Type": "Season", "IndexNumber": season, "SeriesId": sid,
                 "SeriesName": name, "IsFolder": True, "ImageTags": image_tags(s_n + 6),
                 "UserData": {"Played": season == 1 and s_n == 0}}, sid)
            for ep in range(1, 7):
                played = s_n == 0 and (season == 1 or ep < 3)
                pos = int(300 * TICKS) if (s_n == 0 and season == 2 and ep == 3) else 0
                eid = nid("ep", name, str(season), str(ep))
                # A few themed episodes, for Episodes by theme.
                title, story, aired = THEMED.get((s_n, season, ep), (f"Episode title {season}.{ep}", None, f"{year}-0{season + 2}-{ep + 10}"))
                add({"Id": eid, "Name": title, "PremiereDate": f"{aired}T00:00:00Z", "Type": "Episode", "IndexNumber": ep,
                     "ParentIndexNumber": season, "SeriesId": sid, "SeriesName": name, "SeasonId": se_id,
                     "SeasonName": f"Season {season}",
                     "People": [person("Guest Otter", "GuestStar", "Otto", 5), person("Cee Director", "Director", None, 9)],
                     "ProviderIds": {"Imdb": f"tt06275{season}{ep}"}, "Overview": story or f"In this episode, things happen to {name}. Then more things happen.",
                     "RunTimeTicks": int(RUNTIME * TICKS), "ProductionYear": year, "IsFolder": False, "MediaType": "Video",
                     "ImageTags": {"Primary": f"e{(season * 7 + ep + s_n) % 12}"},
                     "ParentBackdropItemId": sid, "ParentBackdropImageTags": [f"b{s_n + 6}"],
                     "SeriesPrimaryImageTag": f"p{s_n + 6}", "ParentThumbItemId": sid, "ParentThumbImageTag": f"t{s_n + 6}",
                     "UserData": {"Played": played, "PlaybackPositionTicks": pos,
                                  "PlayedPercentage": 45.0 if pos else None,
                                  "LastPlayedDate": f"2026-12-{season * 6 + ep:02d}T20:00:00Z" if played else None}}, se_id)


def add_many(count):
    """Filler movies so the grid has enough to scroll and filter."""
    import random
    rnd = random.Random(7)
    movies = nid("lib", "movies")
    words = ["Beaver", "River", "Dam", "Lodge", "Timber", "Moon", "Pond", "Forest", "Storm", "Otter", "Maple", "Creek"]
    genres = ["Action", "Adventure", "Animation", "Comedy", "Drama", "Family", "Mystery", "Sci-Fi"]
    certs = ["G", "PG", "PG-13", "M", "R"]
    for n in range(count):
        name = f"{rnd.choice(words)} {rnd.choice(words)} {n + 1}"
        if n % 9 == 0:
            name = f"{n + 2} {rnd.choice(words)}s"
        add({
            "Id": nid("many", str(n)), "Name": name, "Type": "Movie", "ProductionYear": rnd.randint(1985, 2025),
            "CommunityRating": round(rnd.uniform(4, 9), 1), "OfficialRating": rnd.choice(certs),
            "Overview": "A filler movie for testing.", "RunTimeTicks": int(rnd.randint(70, 160) * 60 * TICKS),
            "Genres": rnd.sample(genres, 2), "Tags": ["Kids"] if n % 5 == 0 else [],
            "ImageTags": image_tags(n % 12), "BackdropImageTags": [f"b{n % 12}"], "IsFolder": False,
            "MediaType": "Video", "DateCreated": f"2026-{rnd.randint(1, 12):02d}-{rnd.randint(1, 28):02d}T00:00:00Z",
            "UserData": {"Played": n % 4 == 0, "PlaybackPositionTicks": 0, "IsFavorite": n % 7 == 0, "PlayCount": n % 4,
                         "LastPlayedDate": f"2026-11-{n % 28 + 1:02d}T20:00:00Z" if n % 4 == 0 else None},
        }, movies)


def apply_filters(items, q):
    """The /Items filter and sort parameters the app uses."""
    def arg(name):
        return q.get(name, [None])[0]
    flt = set((arg("filters") or "").split(",")) - {""}
    ud = lambda i: i.get("UserData") or {}
    if "IsPlayed" in flt:
        items = [i for i in items if ud(i).get("Played")]
    if "IsUnplayed" in flt:
        items = [i for i in items if not ud(i).get("Played")]
    if "IsFavorite" in flt:
        items = [i for i in items if ud(i).get("IsFavorite")]
    if "IsResumable" in flt:
        items = [i for i in items if ud(i).get("PlaybackPositionTicks")]
    if arg("ids"):
        want = set(arg("ids").split(","))
        items = [i for i in items if i["Id"] in want]
    if arg("studioIds"):
        want = set(arg("studioIds").split("|"))
        items = [i for i in items if want & {s["Id"] for s in i.get("Studios", [])}]
    if arg("genres"):
        want = set(arg("genres").split("|"))
        items = [i for i in items if want & set(i.get("Genres", []))]
    if arg("tags"):
        want = set(arg("tags").split("|"))
        items = [i for i in items if want & set(i.get("Tags", []))]
    if arg("years"):
        want = {int(y) for y in arg("years").split(",")}
        items = [i for i in items if i.get("ProductionYear") in want]
    if arg("officialRatings"):
        want = set(arg("officialRatings").split("|"))
        items = [i for i in items if i.get("OfficialRating") in want]
    if arg("seriesStatus"):
        want = set(arg("seriesStatus").split(","))
        items = [i for i in items if i.get("Status") in want]
    if arg("nameStartsWith"):
        items = [i for i in items if i["Name"].upper().startswith(arg("nameStartsWith").upper())]
    if arg("nameLessThan"):
        items = [i for i in items if i["Name"].upper() < arg("nameLessThan").upper()]
    if arg("nameStartsWithOrGreater"):
        items = [i for i in items if i["Name"].upper() >= arg("nameStartsWithOrGreater").upper()]
    sort = (arg("sortBy") or "SortName").split(",")[0]
    keys = {"SortName": lambda i: i["Name"].lower(), "CommunityRating": lambda i: i.get("CommunityRating") or 0,
            "DateCreated": lambda i: i.get("DateCreated", ""), "ProductionYear": lambda i: i.get("ProductionYear") or 0,
            "PremiereDate": lambda i: i.get("ProductionYear") or 0, "Runtime": lambda i: i.get("RunTimeTicks") or 0,
            "OfficialRating": lambda i: i.get("OfficialRating") or "", "PlayCount": lambda i: ud(i).get("PlayCount") or 0,
            "DatePlayed": lambda i: ud(i).get("LastPlayedDate") or ""}
    if sort == "Random":
        import random
        random.shuffle(items)
    else:
        items.sort(key=keys.get(sort, keys["SortName"]), reverse=arg("sortOrder") == "Descending")
    return items


TRICKPLAY_DIR = None
TRICK = {"Width": 320, "Height": 180, "TileWidth": 10, "TileHeight": 10, "Interval": 10000}


def make_trickplay(video, outdir):
    """Thumbnail sheets like Jellyfin's: one frame every 10 s, 10x10 per sheet."""
    global TRICKPLAY_DIR
    TRICKPLAY_DIR = os.path.join(outdir, "trickplay")
    os.makedirs(TRICKPLAY_DIR, exist_ok=True)
    if not os.path.exists(os.path.join(TRICKPLAY_DIR, "0.jpg")):
        subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-y", "-i", video, "-vf",
                        "fps=1/10,scale=320:180:force_original_aspect_ratio=increase,crop=320:180,tile=10x10",
                        "-start_number", "0", os.path.join(TRICKPLAY_DIR, "%d.jpg")], check=True)
    TRICK["ThumbnailCount"] = int(RUNTIME // 10) + 1


def make_frames(video, outdir, count=12):
    for i in range(count):
        t = 20 + i * (RUNTIME - 40) / count
        p = os.path.join(outdir, f"f{i}")
        if not os.path.exists(p + "_b.jpg"):
            subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-y", "-ss", str(t), "-i", video, "-frames:v", "1",
                            "-vf", "scale=1280:720:force_original_aspect_ratio=increase,crop=1280:720", p + "_b.jpg"], check=True)
            subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-y", "-i", p + "_b.jpg",
                            "-vf", "crop=480:720,scale=400:600", p + "_p.jpg"], check=True)
        FRAMES.append((p + "_p.jpg", p + "_b.jpg"))


def item_by_id(i):
    it = ITEMS.get(i)
    return dict(it) if it else None


def all_of_type(t):
    return [dict(v) for v in ITEMS.values() if v["Type"] == t]


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        if os.environ.get("MOCK_VERBOSE"):
            super().log_message(fmt, *args)

    def send_json(self, obj, code=200):
        body = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def no_content(self):
        self.send_response(204)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def page(self, items, q):
        start = int(q.get("startIndex", q.get("StartIndex", ["0"]))[0])
        limit = int(q.get("limit", q.get("Limit", ["1000"]))[0])
        return {"Items": items[start:start + limit], "TotalRecordCount": len(items), "StartIndex": start}

    def do_POST(self):
        u = urlparse(self.path)
        n = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(n) if n else b""
        p = u.path
        if p == "/Users/AuthenticateByName":
            name = json.loads(body or b"{}").get("Username", "tester")
            return self.send_json({"User": {"Id": USER_ID, "Name": name, "ServerId": SERVER_ID},
                                   "AccessToken": uuid.uuid4().hex, "ServerId": SERVER_ID, "SessionInfo": {}})
        m = re.match(r"^/Items/([^/]+)/PlaybackInfo$", p)
        if m:
            iid = m.group(1)
            streams = [{"Index": 0, "Type": "Video", "Codec": "h264", "Width": 640, "Height": 480},
                       {"Index": 1, "Type": "Audio", "Codec": "aac", "Language": "eng", "Channels": 2, "IsDefault": True}]
            for n, (lang, name) in enumerate(DOWNLOADED_SUBS.get(iid, [])):
                idx = 2 + n
                streams.append({"Index": idx, "Type": "Subtitle", "Codec": "srt", "Language": lang, "DisplayTitle": name,
                                "IsExternal": True, "DeliveryMethod": "External",
                                "DeliveryUrl": f"/Videos/{iid}/{iid}/Subtitles/{idx}/0/Stream.srt"})
            return self.send_json({"PlaySessionId": uuid.uuid4().hex, "MediaSources": [{
                "Id": iid, "Name": "Default", "Container": "mkv", "Protocol": "File",
                "SupportsDirectPlay": True, "SupportsDirectStream": True, "SupportsTranscoding": True,
                "RunTimeTicks": int(RUNTIME * TICKS), "MediaStreams": streams}]})
        if p.startswith("/SyncPlay/"):
            action = p.split("/")[2]
            d = json.loads(body or b"{}")
            print("SYNC", action, json.dumps(d)[:120], flush=True)
            upd = lambda kind, data: push({"MessageType": "SyncPlayGroupUpdate", "Data": {"GroupId": GROUP.get("id"), "Type": kind, "Data": data}})
            if action in ("New", "Join"):
                if action == "New":
                    GROUP.clear()
                    GROUP.update({"id": uuid.uuid4().hex, "name": d.get("GroupName", "Group"), "playing": False})
                upd("GroupJoined", {"GroupId": GROUP["id"], "GroupName": GROUP["name"], "State": "Idle", "Participants": ["tester"]})
                if GROUP.get("item"):
                    upd("PlayQueue", {"Playlist": [{"ItemId": GROUP["item"], "PlaylistItemId": GROUP["entry"]}],
                                      "PlayingItemIndex": 0, "StartPositionTicks": GROUP.get("ticks", 0), "IsPlaying": False})
            elif action == "Leave":
                upd("GroupLeft", GROUP.get("id"))
                GROUP.clear()
            elif action == "SetNewQueue":
                GROUP.update({"item": d["PlayingQueue"][0], "entry": uuid.uuid4().hex, "ticks": d.get("StartPositionTicks", 0)})
                upd("PlayQueue", {"Playlist": [{"ItemId": GROUP["item"], "PlaylistItemId": GROUP["entry"]}],
                                  "PlayingItemIndex": 0, "StartPositionTicks": GROUP["ticks"], "IsPlaying": False})
            elif action == "Ready":
                GROUP["ticks"] = d.get("PositionTicks", 0)
                if not GROUP.get("playing"):
                    GROUP["playing"] = True
                    sync_cmd("Unpause", GROUP["ticks"])
            elif action == "Pause":
                GROUP["playing"] = False
                sync_cmd("Pause", GROUP.get("ticks", 0))
            elif action == "Unpause":
                GROUP["playing"] = True
                sync_cmd("Unpause", GROUP.get("ticks", 0))
            elif action == "Seek":
                GROUP["ticks"] = d.get("PositionTicks", 0)
                GROUP["playing"] = False
                sync_cmd("Seek", GROUP["ticks"])
            return self.no_content()
        if p in ("/Users", f"/Users/{USER_ID}"):
            d = json.loads(body or b"{}")
            ME["Name"] = d.get("Name") or ME["Name"]
            print("POST user renamed", ME["Name"], flush=True)
            return self.no_content()
        if p in ("/Users/Password", f"/Users/{USER_ID}/Password"):
            d = json.loads(body or b"{}")
            if (d.get("CurrentPw") or "") != ME["Password"]:
                print("POST password refused", flush=True)
                return self.send_json({"error": "Invalid user or password entered."}, 403)
            ME["Password"] = d.get("NewPw") or ""
            print("POST password changed", flush=True)
            return self.no_content()
        if p in ("/UserImage", f"/Users/{USER_ID}/Images/Primary"):
            ME["Image"] = base64.b64decode(body)
            print("POST user image", len(ME["Image"]), "bytes", self.headers.get("Content-Type"), flush=True)
            return self.no_content()
        if p == "/Playlists":
            d = json.loads(body or b"{}")
            pid = nid("playlist", d.get("Name", ""), uuid.uuid4().hex)
            add({"Id": pid, "Name": d.get("Name", "Playlist"), "Type": "Playlist", "IsFolder": True,
                 "MediaType": "Video", "ImageTags": {}, "ChildCount": 0})
            for i in d.get("Ids", []):
                CHILDREN.setdefault(pid, []).append(i)
            print("POST playlist created", d.get("Name"), d.get("Ids"), flush=True)
            return self.send_json({"Id": pid})
        m = re.match(r"^/Playlists/([^/]+)/Items$", p)
        if m:
            ids = parse_qs(u.query).get("ids", [""])[0].split(",")
            CHILDREN.setdefault(m.group(1), []).extend(i for i in ids if i)
            print("POST playlist add", m.group(1), ids, flush=True)
            return self.no_content()
        if p == "/QuickConnect/Authorize":
            print("POST quick connect approve", parse_qs(u.query).get("code"), flush=True)
            return self.send_json(True)
        m = re.match(r"^/Items/([^/]+)/RemoteSearch/Subtitles/([^/]+)$", p)
        if m:
            iid, sub_id = m.group(1), m.group(2)
            lang, _, name = sub_id.partition("_")
            DOWNLOADED_SUBS.setdefault(iid, []).append((lang, name.replace("-", " ")))
            print("POST subtitle download", iid, sub_id, flush=True)
            return self.no_content()
        if p.startswith("/Sessions/") or p.startswith("/UserPlayedItems/") or p.startswith("/UserFavoriteItems/"):
            print("POST", p, body[:160].decode(errors="replace"), flush=True)
            return self.no_content()
        self.send_json({"error": "not found"}, 404)

    def do_DELETE(self):
        print("DELETE", self.path, flush=True)
        if urlparse(self.path).path in ("/UserImage", f"/Users/{USER_ID}/Images/Primary"):
            ME["Image"] = None
        self.no_content()

    def do_HEAD(self):
        self.do_GET(head=True)

    def do_GET(self, head=False):
        u = urlparse(self.path)
        q = parse_qs(u.query)
        p = u.path
        if p == "/socket" and self.headers.get("Upgrade", "").lower() == "websocket":
            return self.socket()
        if p == "/System/Info/Public":
            return self.send_json({"ServerName": "Mock Jellyfin", "Version": "12.4.0", "Id": SERVER_ID,
                                   "ProductName": "Jellyfin Server", "StartupWizardCompleted": True})
        if p == "/Users/Public":
            return self.send_json([{"Name": ME["Name"], "Id": USER_ID, "HasPassword": bool(ME["Password"])}])
        if p == "/Users/Me":
            img = hashlib.sha1(ME["Image"]).hexdigest()[:8] if ME["Image"] else None
            return self.send_json({"Id": USER_ID, "Name": ME["Name"], "ServerId": SERVER_ID,
                                   "HasPassword": bool(ME["Password"]), "PrimaryImageTag": img,
                                   "Configuration": {}, "Policy": {"IsAdministrator": False}})
        if p == "/Studios":
            parent = q.get("parentId", [None])[0]
            types = ",".join(q.get("includeItemTypes", [])).split(",") if q.get("includeItemTypes") else []
            used = {}
            for v in ITEMS.values():
                if types and v.get("Type") not in types:
                    continue
                if parent and v["Id"] not in CHILDREN.get(parent, []):
                    continue
                for s in v.get("Studios", []):
                    used[s["Id"]] = item_by_id(s["Id"])
            items = sorted(used.values(), key=lambda i: i["Name"].lower())
            return self.send_json(self.page(items, q))
        if p == "/QuickConnect/Enabled":
            return self.send_json(False)
        if p == "/UserViews":
            return self.send_json(self.page([item_by_id(nid("lib", "movies")), item_by_id(nid("lib", "shows"))], q))
        if p == "/UserItems/Resume":
            items = [dict(v) for v in ITEMS.values() if v.get("UserData", {}).get("PlaybackPositionTicks")]
            return self.send_json(self.page(items, q))
        if p == "/Shows/NextUp":
            items = []
            for s in all_of_type("Series"):
                eps = [v for v in ITEMS.values() if v["Type"] == "Episode" and v["SeriesId"] == s["Id"]]
                eps.sort(key=lambda e: (e["ParentIndexNumber"], e["IndexNumber"]))
                nxt = next((e for e in eps if not e["UserData"]["Played"] and not e["UserData"]["PlaybackPositionTicks"]), None)
                if nxt:
                    items.append(dict(nxt))
            return self.send_json(self.page(items, q))
        if p == "/Items/Latest":
            parent = q.get("parentId", [""])[0]
            kids = [item_by_id(i) for i in CHILDREN.get(parent, [])]
            kids.sort(key=lambda x: x.get("DateCreated", ""), reverse=True)
            return self.send_json(kids)
        if p == "/Items":
            parent = q.get("parentId", [None])[0]
            types = ",".join(q.get("includeItemTypes", [])).split(",") if q.get("includeItemTypes") else []
            term = q.get("searchTerm", [None])[0]
            if term:
                items = [dict(v) for v in ITEMS.values() if v["Type"] in ("Movie", "Series", "Episode") and term.lower() in v["Name"].lower()]
            elif types and not parent:
                items = [dict(v) for v in ITEMS.values() if v["Type"] in types]
            elif parent and types:
                items = [dict(v) for v in ITEMS.values() if v["Type"] in types and (parent in (nid("lib", "movies"), nid("lib", "shows")))]
                if q.get("recursive", ["false"])[0] == "true":
                    below, todo = set(), [parent]
                    while todo:
                        for c in CHILDREN.get(todo.pop(), []):
                            if c not in below:
                                below.add(c)
                                todo.append(c)
                    items = [i for i in items if i["Id"] in below]
                else:
                    items = [i for i in items if i["Id"] in CHILDREN.get(parent, [])]
            else:
                items = [item_by_id(i) for i in CHILDREN.get(parent, [])]
            if q.get("personIds"):
                pid = q["personIds"][0]
                items = [dict(v) for v in ITEMS.values() if v.get("Type") in ("Movie", "Series")
                         and any(x.get("Id") == pid for x in v.get("People", []))]
            items = apply_filters(items, q)
            return self.send_json(self.page(items, q))
        if p == "/Items/Filters":
            parent = q.get("parentId", [None])[0]
            kids = [item_by_id(i) for i in CHILDREN.get(parent, [])]
            return self.send_json({
                "Genres": sorted({g for k in kids for g in k.get("Genres", [])}),
                "Tags": sorted({t for k in kids for t in k.get("Tags", [])}),
                "OfficialRatings": sorted({k["OfficialRating"] for k in kids if k.get("OfficialRating")}),
                "Years": sorted({k["ProductionYear"] for k in kids if k.get("ProductionYear")}),
            })
        m = re.match(r"^/Shows/([^/]+)/Seasons$", p)
        if m:
            return self.send_json(self.page([item_by_id(i) for i in CHILDREN.get(m.group(1), [])], q))
        m = re.match(r"^/Shows/([^/]+)/Episodes$", p)
        if m:
            season = q.get("seasonId", [None])[0]
            seasons = [season] if season else CHILDREN.get(m.group(1), [])
            eps = [item_by_id(e) for s in seasons for e in CHILDREN.get(s, [])]
            return self.send_json(self.page(eps, q))
        if p == "/SyncPlay/List":
            return self.send_json([{"GroupId": GROUP["id"], "GroupName": GROUP["name"], "State": "Playing" if GROUP.get("playing") else "Paused",
                                    "Participants": ["tester"]}] if GROUP else [])
        if p == "/GetUtcTime":
            import time
            return self.send_json({"RequestReceptionTime": iso(time.time()), "ResponseTransmissionTime": iso(time.time())})
        if p == "/LiveTv/Info":
            return self.send_json({"IsEnabled": True, "Services": [{"Name": "Mock tuner"}]})
        if p == "/LiveTv/Channels":
            chans = [dict(v) for v in ITEMS.values() if v["Type"] == "TvChannel"]
            for c in chans:
                c["CurrentProgram"] = programs(c["Id"], 1)[0]
            return self.send_json({"Items": chans, "TotalRecordCount": len(chans), "StartIndex": 0})
        if p == "/LiveTv/Programs":
            cid = q.get("channelIds", [""])[0]
            progs = programs(cid)
            return self.send_json({"Items": progs, "TotalRecordCount": len(progs), "StartIndex": 0})
        if p == "/LiveTv/Recordings":
            recs = [dict(v) for v in ITEMS.values() if v["Type"] == "Recording"]
            return self.send_json({"Items": recs, "TotalRecordCount": len(recs), "StartIndex": 0})
        if p == "/Persons":
            term = (q.get("searchTerm", [""])[0] or "").lower()
            people = [dict(v) for v in ITEMS.values() if v["Type"] == "Person" and term in v["Name"].lower()]
            return self.send_json({"Items": people, "TotalRecordCount": len(people), "StartIndex": 0})
        if p == "/Sessions":
            return self.send_json([
                {"Id": "sess-tv", "DeviceName": "Living room TV", "Client": "Jellyfin Android TV", "DeviceId": "tv-1",
                 "SupportsRemoteControl": True},
                {"Id": "sess-web", "DeviceName": "Firefox", "Client": "Jellyfin Web", "DeviceId": "web-1",
                 "SupportsRemoteControl": True, "NowPlayingItem": {"Id": "x", "Name": "Pond Life"}}])
        m = re.match(r"^/Playlists/([^/]+)/Items$", p)
        if m:
            kids = [item_by_id(i) for i in CHILDREN.get(m.group(1), [])]
            return self.send_json({"Items": kids, "TotalRecordCount": len(kids), "StartIndex": 0})
        m = re.match(r"^/Items/([^/]+)/(Similar|SpecialFeatures|LocalTrailers|ThemeSongs)$", p)
        if m:
            iid, what = m.group(1), m.group(2)
            it = ITEMS.get(iid, {})
            if what == "Similar":
                same = [dict(v) for v in ITEMS.values() if v.get("Type") == it.get("Type") and v["Id"] != iid][:12]
                return self.send_json({"Items": same, "TotalRecordCount": len(same), "StartIndex": 0})
            if what == "ThemeSongs":
                return self.send_json({"Items": [], "TotalRecordCount": 0, "StartIndex": 0})
            n = it.get("LocalTrailerCount", 0) if what == "LocalTrailers" else it.get("SpecialFeatureCount", 0)
            kinds = ["BehindTheScenes", "DeletedScene"]
            out = [{"Id": nid(what, iid, str(k)), "Name": ("Trailer" if what == "LocalTrailers" else f"Extra {k + 1}"),
                    "Type": "Trailer" if what == "LocalTrailers" else "Video", "MediaType": "Video",
                    "ExtraType": "Trailer" if what == "LocalTrailers" else kinds[k % 2],
                    "RunTimeTicks": int(90 * TICKS), "ImageTags": {}, "IsFolder": False} for k in range(n)]
            return self.send_json(out)
        m = re.match(r"^/Items/([^/]+)/RemoteSearch/Subtitles/([^/]+)$", p)
        if m:
            lang = m.group(2)
            return self.send_json([
                {"Id": f"{lang}_Mock-Subs-{n}", "ProviderName": "Open Subtitles", "Name": f"Mock.Subs.{n}.{lang}.srt",
                 "Format": "srt", "CommunityRating": 8.5 - n, "DownloadCount": 1000 // n, "IsHashMatch": n == 1,
                 "ThreeLetterISOLanguageName": lang} for n in (1, 2, 3)])
        m = re.match(r"^/Videos/[^/]+/[^/]+/Subtitles/(\d+)/.*Stream\.srt$", p)
        if m:
            body = f"1\n00:00:01,000 --> 00:10:00,000\nDOWNLOADED SUBTITLE {m.group(1)}\n".encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            return self.wfile.write(body)
        m = re.match(r"^/MediaSegments/([^/]+)$", p)
        if m:
            it = ITEMS.get(m.group(1), {})
            segs = [{"Id": uuid.uuid4().hex, "ItemId": m.group(1), "Type": "Intro",
                     "StartTicks": 5 * TICKS, "EndTicks": 25 * TICKS},
                    {"Id": uuid.uuid4().hex, "ItemId": m.group(1), "Type": "Outro",
                     "StartTicks": int((RUNTIME - 40) * TICKS), "EndTicks": int(RUNTIME * TICKS)}] if it.get("Type") == "Episode" else []
            return self.send_json({"Items": segs, "TotalRecordCount": len(segs), "StartIndex": 0})
        m = re.match(r"^/Items/([^/]+)/Images/([A-Za-z]+)", p)
        if m:
            it = ITEMS.get(m.group(1), {})
            kind = m.group(2)
            tag = q.get("tag", [""])[0] or "0"
            idx = int(re.sub(r"\D", "", tag) or 0) % len(FRAMES)
            if kind == "Logo":
                return self.send_json({"error": "no logo"}, 404)
            path = FRAMES[idx][1] if kind in ("Backdrop", "Thumb") or it.get("Type") == "Episode" else FRAMES[idx][0]
            data = open(path, "rb").read()
            self.send_response(200)
            self.send_header("Content-Type", "image/jpeg")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            if not head:
                self.wfile.write(data)
            return
        m = re.match(r"^/Items/([^/]+)$", p)
        if m:
            it = item_by_id(m.group(1))
            if it and it.get("MediaType") == "Video" and TRICKPLAY_DIR:
                it["Trickplay"] = {it["Id"]: {"320": TRICK}}
            if it and it.get("MediaType") == "Video":
                # Like Jellyfin, the full item carries its file and streams.
                folder = f"/media/tv/{it['SeriesName']}" if it.get("SeriesName") else "/media/movies"
                it = dict(it, MediaSources=[{
                    "Id": it["Id"], "Name": "Default", "Container": "mkv", "Path": f"{folder}/{it['Name']}.mkv",
                    "Size": 734003200, "Bitrate": 4400000, "RunTimeTicks": it.get("RunTimeTicks"),
                    "MediaStreams": [
                        {"Index": 0, "Type": "Video", "Codec": "h264", "Profile": "High", "Width": 1920, "Height": 1080,
                         "RealFrameRate": 23.976, "BitDepth": 8, "VideoRangeType": "SDR", "BitRate": 4000000},
                        {"Index": 1, "Type": "Audio", "Codec": "ac3", "Language": "eng", "ChannelLayout": "5.1",
                         "Channels": 6, "SampleRate": 48000, "BitRate": 384000, "IsDefault": True},
                        {"Index": 2, "Type": "Audio", "Codec": "aac", "Language": "fre", "ChannelLayout": "stereo",
                         "Channels": 2, "SampleRate": 48000, "BitRate": 128000, "Title": "Commentary"},
                        {"Index": 3, "Type": "Subtitle", "Codec": "subrip", "Language": "eng", "IsExternal": True},
                        {"Index": 4, "Type": "Subtitle", "Codec": "pgssub", "Language": "eng", "IsForced": True},
                    ]}])
            return self.send_json(it) if it else self.send_json({"error": "not found"}, 404)
        m = re.match(r"^/Videos/[^/]+/Trickplay/320/(\d+)\.jpg$", p)
        if m and TRICKPLAY_DIR:
            path = os.path.join(TRICKPLAY_DIR, f"{m.group(1)}.jpg")
            if os.path.exists(path):
                data = open(path, "rb").read()
                self.send_response(200)
                self.send_header("Content-Type", "image/jpeg")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                return self.wfile.write(data)
        m = re.match(r"^/(Videos|Audio)/([^/]+)/stream", p)
        if m:
            return self.stream(head)
        self.send_json({"error": "not found", "path": p}, 404)

    def socket(self):
        """Minimal session socket: ForceKeepAlive, then (with --cast-after) a Play command."""
        key = self.headers["Sec-WebSocket-Key"]
        accept = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
        self.send_response(101)
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", accept)
        self.end_headers()
        print("socket connected", flush=True)

        def send(obj):
            data = json.dumps(obj).encode()
            head = bytes([0x81]) + (bytes([len(data)]) if len(data) < 126 else bytes([126]) + struct.pack(">H", len(data)))
            self.wfile.write(head + data)
            self.wfile.flush()

        send({"MessageType": "ForceKeepAlive", "Data": 60})
        SOCKETS.append(send)
        if CAST_AFTER is not None:
            time.sleep(CAST_AFTER)
            ep = next(v for v in ITEMS.values() if v["Type"] == "Episode" and v["IndexNumber"] == 1 and v["ParentIndexNumber"] == 1)
            send({"MessageType": "GeneralCommand", "Data": {"Name": "DisplayMessage", "Arguments": {"Header": "Mock", "Text": "casting"}}})
            send({"MessageType": "Play", "Data": {"ItemIds": [ep["Id"]], "StartPositionTicks": 30 * TICKS, "PlayCommand": "PlayNow"}})
            print("sent Play", ep["Id"], flush=True)
        # Hold the connection; read and discard client frames until it closes.
        try:
            while self.rfile.read(1):
                pass
        except OSError:
            pass

    def stream(self, head):
        size = os.path.getsize(VIDEO)
        rng = self.headers.get("Range")
        start, end = 0, size - 1
        if rng and rng.startswith("bytes="):
            a, _, b = rng[6:].partition("-")
            start = int(a) if a else 0
            end = int(b) if b else size - 1
        length = end - start + 1
        self.send_response(206 if rng else 200)
        self.send_header("Content-Type", "video/x-matroska")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(length))
        if rng:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.end_headers()
        if head:
            return
        with open(VIDEO, "rb") as f:
            f.seek(start)
            left = length
            try:
                while left > 0:
                    chunk = f.read(min(1 << 16, left))
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    left -= len(chunk)
            except (BrokenPipeError, ConnectionResetError):
                pass


def main():
    global VIDEO
    ap = argparse.ArgumentParser()
    ap.add_argument("--video", required=True)
    ap.add_argument("--port", type=int, default=8097)
    ap.add_argument("--cast-after", type=float, help="send a Play command this many seconds after /socket connects")
    ap.add_argument("--many", type=int, default=0, help="add this many filler movies (scrolling, filters)")
    ap.add_argument("--frames-dir", default=os.path.join(tempfile.gettempdir(), "mock_jellyfin_frames"))
    a = ap.parse_args()
    global CAST_AFTER
    VIDEO = a.video
    CAST_AFTER = a.cast_after
    os.makedirs(a.frames_dir, exist_ok=True)
    make_frames(VIDEO, a.frames_dir)
    make_trickplay(VIDEO, a.frames_dir)
    build_studios()
    build_library()
    add_many(a.many)
    build_live_tv()
    srv = ThreadingHTTPServer(("127.0.0.1", a.port), H)
    print(f"mock jellyfin on http://127.0.0.1:{a.port} ({len(ITEMS)} items)", flush=True)
    srv.serve_forever()


if __name__ == "__main__":
    main()
