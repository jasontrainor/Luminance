#!/usr/bin/env python3
"""Builds Luminance for Android TV and publishes it as a GitHub release.

The Android TV app is the desktop app built for Android, so it carries the desktop's version:
release the desktop first (tools/release_desktop.py X.Y.Z), then

    python3 -I tools/release_tv.py "What changed"

Steps: checks the tree is clean, builds androidtv/app (armeabi-v7a, signed with the release
key in remote/android/key.properties), creates the release `androidtv-vX.Y.Z` on the commit
that's already pushed, and uploads luminance-tv-X.Y.Z.apk. Nothing is committed.

Needs a GitHub token with access to the repo, from GITHUB_TOKEN or git's credential store.
"""

import json
import hashlib
import os
import re
import subprocess
import sys
import urllib.request

REPO = "jasontrainor/Luminance"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TV = os.path.join(ROOT, "androidtv", "app")
KEYS = os.path.join(ROOT, "remote", "android", "key.properties")


def run(*cmd, cwd=ROOT, capture=False):
    print("+", " ".join(cmd), flush=True)
    r = subprocess.run(cmd, cwd=cwd, check=True, text=True, capture_output=capture)
    return r.stdout if capture else None


def token():
    if os.environ.get("GITHUB_TOKEN"):
        return os.environ["GITHUB_TOKEN"]
    out = subprocess.run(["git", "credential", "fill"], input="protocol=https\nhost=github.com\n\n",
                         text=True, capture_output=True, cwd=ROOT).stdout
    for line in out.splitlines():
        if line.startswith("password="):
            return line.split("=", 1)[1]
    sys.exit("No GitHub token: set GITHUB_TOKEN or sign in to GitHub with git once.")


def api(method, url, tok, body=None, data=None, content_type="application/json"):
    payload = data if data is not None else (json.dumps(body).encode() if body is not None else None)
    req = urllib.request.Request(url, data=payload, method=method, headers={
        "Authorization": f"Bearer {tok}",
        "Accept": "application/vnd.github+json",
        "Content-Type": content_type,
        "User-Agent": "luminance-release",
    })
    with urllib.request.urlopen(req) as r:
        return json.loads(r.read() or b"null")


def main():
    notes = sys.argv[1] if len(sys.argv) > 1 else ""
    text = open(os.path.join(ROOT, "desktop", "Cargo.toml")).read()
    version = re.search(r'(?m)^version = "([^"]+)"', text).group(1)
    tag = f"androidtv-v{version}"

    if not os.path.exists(KEYS):
        sys.exit("remote/android/key.properties is missing: releases are signed with the release key.")
    if run("git", "status", "--porcelain", capture=True).strip():
        sys.exit("Commit or stash your changes first.")
    run("git", "fetch", "-q", "origin")
    sha = run("git", "rev-parse", "HEAD", capture=True).strip()
    if run("git", "rev-parse", "origin/main", capture=True).strip() != sha:
        sys.exit("Push first: the release is made from the commit on GitHub.")
    tok = token()

    env = dict(os.environ, KEY_PROPERTIES=KEYS)
    print("+ androidtv/app/build_apk.sh", flush=True)
    subprocess.run([os.path.join(TV, "build_apk.sh")], cwd=TV, env=env, check=True)
    apk = os.path.join(TV, "luminance-tv.apk")

    rel = api("POST", f"https://api.github.com/repos/{REPO}/releases", tok, {
        "tag_name": tag,
        "target_commitish": sha,
        "name": f"Luminance for Android TV {version}",
        "body": notes,
    })
    name = f"luminance-tv-{version}.apk"
    upload = rel["upload_url"].split("{")[0] + f"?name={name}"
    with open(apk, "rb") as f:
        data = f.read()
    api("POST", upload, tok, data=data, content_type="application/vnd.android.package-archive")
    # The TV's updater installs only a download that matches this.
    digest = hashlib.sha256(data).hexdigest()
    upload = rel["upload_url"].split("{")[0] + f"?name={name}.sha256"
    api("POST", upload, tok, data=f"{digest}  {name}\n".encode(), content_type="text/plain")
    print(f"Released {tag}: {rel['html_url']}")


if __name__ == "__main__":
    main()
