#!/usr/bin/env bash
# Verify our locally built archives without installing or changing a user profile.
set -euo pipefail
if [[ "$(uname -s)" != Darwin ]]; then
    echo "Package checks require macOS." >&2
    exit 2
fi
if [[ $# != 1 ]]; then
    echo "Usage: bash scripts/macos/check-packages.sh dist/macos-1.8.8" >&2
    exit 2
fi
cd -- "$1"
shasum -a 256 -c SHA256SUMS-macos.txt
disk=$(awk '/\.dmg$/ {print $2}' SHA256SUMS-macos.txt)
archive=$(awk '/\.zip$/ {print $2}' SHA256SUMS-macos.txt)
[[ -f "$disk" && -f "$archive" ]]
scratch=$(mktemp -d "${TMPDIR:-/tmp}/auralis-packages-XXXXXXXX")
volume="$scratch/mounted"
attached=false
cleanup() {
    if $attached; then
        hdiutil detach "$volume" || return 1
    fi
    rm -rf -- "$scratch"
}
trap cleanup EXIT
mkdir "$volume"
hdiutil verify "$disk"
hdiutil attach -readonly -nobrowse -mountpoint "$volume" "$disk"
attached=true
[[ "$(readlink "$volume/Applications")" == /Applications ]]
ditto -x -k --rsrc "$archive" "$scratch/zip"
for app in "$volume/AuralisMusic.app" "$scratch/zip/AuralisMusic.app"; do
    plutil -lint "$app/Contents/Info.plist"
    codesign --verify --deep --strict --all-architectures --verbose=2 "$app"
    icon="$app/"$'Icon\r'
    [[ -f "$icon" && ! -x "$icon" ]]
    # Check the actual Finder resource, without relying on the cached preview.
    python3 - "$app" "$icon" <<'PY'
from pathlib import Path
import subprocess, sys
app, icon = map(Path, sys.argv[1:])
flags = bytes.fromhex(subprocess.check_output(
    ["xattr", "-px", "com.apple.FinderInfo", app], text=True))
assert int.from_bytes(flags[8:10], "big") & 0x0400
assert b"icns" in (icon / "..namedfork/rsrc").read_bytes()
print("PASS custom Finder icon and folder flag")
PY
    exe="$app/Contents/MacOS/AuralisMusic"
    [[ -x "$exe" ]]
    archs=$(file -b "$exe")
    if [[ "$disk" == *-universal.dmg ]]; then
        [[ "$archs" == *arm64* && "$archs" == *x86_64* ]]
    fi
    echo "$archs"
done
diff -rq "$volume/AuralisMusic.app" "$scratch/zip/AuralisMusic.app"
echo "PASS application bundles, architecture, signature, installation link and checksums"
