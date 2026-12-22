#!/usr/bin/env python3
"""Builds the desktop app and publishes it as a GitHub release.

Installed copies look for releases tagged `desktop-vX.Y.Z` with a Linux archive and its
checksum attached, and offer them as an update (Settings > About), so this is all it takes:

    python3 -I tools/release_desktop.py 0.2.0 "What changed"

Steps: checks the tree is clean, sets the version in desktop/Cargo.toml, builds a release
binary, packs it with the launcher entry and icon as luminance-X.Y.Z-linux-x86_64.tar.gz
(plus a .sha256), commits and pushes the version bump, creates the release and uploads both.

Needs a GitHub token with access to the repo, from GITHUB_TOKEN or git's credential store.
"""

import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import urllib.request

REPO = "jasontrainor/Luminance"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DESKTOP = os.path.join(ROOT, "desktop")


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


def pack(version, binary):
    """The release archive: luminance-X.Y.Z/{luminance, luminance.desktop, luminance.svg}."""
    top = f"luminance-{version}"
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tar:
        for path, name, mode in [
            (binary, "luminance", 0o755),
            (os.path.join(ROOT, "packaging", "luminance.desktop"), "luminance.desktop", 0o644),
            (os.path.join(ROOT, "packaging", "luminance.svg"), "luminance.svg", 0o644),
        ]:
            info = tar.gettarinfo(path, arcname=f"{top}/{name}")
            info.mode, info.uid, info.gid, info.uname, info.gname = mode, 0, 0, "", ""
            with open(path, "rb") as f:
                tar.addfile(info, f)
    return buf.getvalue()


def main():
    if len(sys.argv) < 2 or not re.fullmatch(r"\d+\.\d+\.\d+", sys.argv[1]):
        sys.exit(__doc__)
    version = sys.argv[1]
    notes = sys.argv[2] if len(sys.argv) > 2 else ""
    tag = f"desktop-v{version}"

    if run("git", "status", "--porcelain", capture=True).strip():
        sys.exit("Commit or stash your changes first.")
    tok = token()

    cargo = os.path.join(DESKTOP, "Cargo.toml")
    text = open(cargo).read()
    text = re.sub(r'(?m)^(\[workspace\.package\][^\[]*?^version = )"[^"]*"', rf'\1"{version}"', text)
    open(cargo, "w").write(text)

    run(os.path.join(ROOT, "tools", "trim_build.sh"))
    run("cargo", "build", "--release", "-p", "app", cwd=DESKTOP)
    binary = os.path.join(DESKTOP, "target", "release", "luminance")
    archive = pack(version, binary)
    name = f"luminance-{version}-linux-x86_64.tar.gz"
    checksum = f"{hashlib.sha256(archive).hexdigest()}  {name}\n".encode()

    # The Android TV app builds the same crates: its lockfile carries the new version too.
    tv = os.path.join(ROOT, "androidtv", "app")
    if os.path.exists(os.path.join(tv, "Cargo.lock")):
        run("cargo", "metadata", "--format-version", "1", "--offline", "--manifest-path",
            os.path.join(tv, "Cargo.toml"), capture=True)
    run("git", "commit", "-am", f"Desktop {version}")
    run("git", "push")
    sha = run("git", "rev-parse", "HEAD", capture=True).strip()

    rel = api("POST", f"https://api.github.com/repos/{REPO}/releases", tok, {
        "tag_name": tag,
        "target_commitish": sha,
        "name": f"Luminance {version} for Linux",
        "body": notes,
    })
    upload = rel["upload_url"].split("{")[0]
    api("POST", f"{upload}?name={name}", tok, data=archive, content_type="application/gzip")
    api("POST", f"{upload}?name={name}.sha256", tok, data=checksum, content_type="text/plain")
    print(f"Released {tag}: {rel['html_url']}")


if __name__ == "__main__":
    main()
