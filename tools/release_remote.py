#!/usr/bin/env python3
"""Builds a signed release APK of the Android remote and publishes it as a GitHub release.

Installed remotes look for releases tagged `remote-vX.Y.Z` with an .apk attached and offer
them as an update, so this is all it takes to ship one:

    python3 -I tools/release_remote.py 1.0.1 "What changed"

Steps: checks the tree is clean, sets the version in remote/pubspec.yaml, builds the APK
(signed with the key named in remote/android/key.properties), commits and pushes the
version bump, creates the release and uploads the APK.

Needs a GitHub token with access to the repo, from GITHUB_TOKEN or git's credential store.
The repo must be public for phones to download the update.
"""

import json
import os
import re
import subprocess
import sys
import urllib.request

REPO = "jasontrainor/Luminance"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REMOTE = os.path.join(ROOT, "remote")
FLUTTER = os.path.expanduser("~/Android/flutter/bin/flutter")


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
    if len(sys.argv) < 2 or not re.fullmatch(r"\d+\.\d+\.\d+", sys.argv[1]):
        sys.exit(__doc__)
    version = sys.argv[1]
    notes = sys.argv[2] if len(sys.argv) > 2 else ""
    major, minor, patch = map(int, version.split("."))
    code = major * 10000 + minor * 100 + patch
    tag = f"remote-v{version}"

    if not os.path.exists(os.path.join(REMOTE, "android", "key.properties")):
        sys.exit("remote/android/key.properties is missing: updates must be signed with the release key.")
    if run("git", "status", "--porcelain", capture=True).strip():
        sys.exit("Commit or stash your changes first.")
    tok = token()

    pubspec = os.path.join(REMOTE, "pubspec.yaml")
    text = open(pubspec).read()
    text = re.sub(r"(?m)^version: .*$", f"version: {version}+{code}", text)
    open(pubspec, "w").write(text)

    run(FLUTTER, "build", "apk", "--release", "--build-name", version, "--build-number", str(code), cwd=REMOTE)
    apk = os.path.join(REMOTE, "build", "app", "outputs", "flutter-apk", "app-release.apk")

    run("git", "commit", "-am", f"Remote {version}")
    run("git", "push")
    sha = run("git", "rev-parse", "HEAD", capture=True).strip()

    rel = api("POST", f"https://api.github.com/repos/{REPO}/releases", tok, {
        "tag_name": tag,
        "target_commitish": sha,
        "name": f"Luminance Remote {version}",
        "body": notes,
    })
    name = f"luminance-remote-{version}.apk"
    upload = rel["upload_url"].split("{")[0] + f"?name={name}"
    with open(apk, "rb") as f:
        api("POST", upload, tok, data=f.read(), content_type="application/vnd.android.package-archive")
    print(f"Released {tag}: {rel['html_url']}")


if __name__ == "__main__":
    main()
