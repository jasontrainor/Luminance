#!/bin/sh
# Keeps the build caches in check: Cargo never removes old build output, so desktop/target
# grows with every dependency or compiler change. Over the limit (in GB, default 10) it clears
# the test/check build (target/debug) first, then everything if that wasn't enough. The phone
# app's build folder gets the same treatment over 3 GB. All of it is rebuilt when needed.
# Run by install.sh and release_desktop.py; safe to run any time.
cd "$(dirname "$0")/.." || exit 1
limit_gb=${1:-10}
size_gb() { [ -d "$1" ] && du -s --block-size=1G "$1" | cut -f1 || echo 0; }

if [ "$(size_gb desktop/target)" -gt "$limit_gb" ]; then
    echo "desktop/target is over ${limit_gb} GB: clearing the test build"
    rm -rf desktop/target/debug
    if [ "$(size_gb desktop/target)" -gt "$limit_gb" ]; then
        echo "still over: clearing all of desktop/target"
        rm -rf desktop/target
    fi
fi
if [ "$(size_gb remote/build)" -gt 3 ]; then
    echo "remote/build is over 3 GB: clearing it"
    rm -rf remote/build
fi
