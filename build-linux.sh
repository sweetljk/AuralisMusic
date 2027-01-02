#!/usr/bin/env bash
# Build a native Linux executable. --pack also emits .deb, AppImage and sources.
set -euo pipefail
cd -- "$(dirname -- "$0")"
[[ $(uname -s) == Linux ]] || { echo "Run under Linux or WSL." >&2; exit 2; }
flags=(--locked)
pack=false
check=false
offline=false
for option in "$@"; do
    case "$option" in
        --check) check=true ;;
        --pack) pack=true ;;
        --offline) flags+=(--offline); offline=true ;;
        *) echo "Usage: bash build-linux.sh [--offline] [--check] [--pack]" >&2; exit 2 ;;
    esac
done

if $check; then
    cargo fmt --all -- --check
    cargo clippy "${flags[@]}" --all-targets -- -D warnings
    cargo test "${flags[@]}"
fi
if ! $pack; then
    exec cargo build --release "${flags[@]}"
fi
[[ $(uname -m) == x86_64 ]] || { echo "These packages target x86_64 Linux." >&2; exit 2; }
for command in python3 objdump desktop-file-validate dpkg-deb mksquashfs sha256sum; do
    command -v "$command" >/dev/null || { echo "Missing tool: $command" >&2; exit 2; }
done

tmp=$(mktemp -d -t auralis-build-XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
out="$PWD/dist/linux"
mkdir -p "$out"
cargo build --release "${flags[@]}" --message-format=json-render-diagnostics >"$tmp/build.jsonl"
# Cargo may place its build-script output under different target layouts.
python3 - "$tmp" <<'PY'
import json, pathlib, sys
tmp = pathlib.Path(sys.argv[1])
binary = logo = None
for line in (tmp / "build.jsonl").read_text().splitlines():
    item = json.loads(line)
    if item["reason"] == "compiler-artifact" and item["target"]["name"] == "AuralisMusic" and item["executable"]:
        binary = pathlib.Path(item["executable"])
    if item["reason"] == "build-script-executed":
        file = pathlib.Path(item["out_dir"]) / "logo.png"
        if file.is_file() and "AuralisMusic" in item["package_id"]:
            logo = file
if not (binary and logo):
    raise SystemExit("Missing AuralisMusic binary or generated icon")
(tmp / "binary").symlink_to(binary)
(tmp / "logo").symlink_to(logo)
PY
version=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -1)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 2
name="AuralisMusic-$version"
id=io.github.sweetljk.AuralisMusic
pkg=packaging/linux
app="$tmp/AppDir"
doc="$app/usr/share/doc/auralismusic"
desktop-file-validate "$pkg/$id.desktop"
if command -v appstreamcli >/dev/null; then
    appstreamcli validate --no-net "$pkg/$id.metainfo.xml"
fi
install -Dm755 "$tmp/binary" "$app/usr/bin/auralismusic"
install -Dm644 "$tmp/logo" "$app/usr/share/icons/hicolor/256x256/apps/$id.png"
install -Dm644 "$pkg/$id.desktop" "$app/usr/share/applications/$id.desktop"
install -Dm644 "$pkg/$id.metainfo.xml" "$app/usr/share/metainfo/$id.metainfo.xml"
install -Dm644 LICENSE "$doc/copyright"
install -m644 README.md THIRD-PARTY.txt assets/fonts/Inter-LICENSE.txt assets/fonts/AuralisHan-LICENSE.txt "$doc"

deb="auralismusic_${version}_amd64.deb"
image="$name-x86_64.AppImage"
source="$name-source.tar.gz"
mkdir -p "$tmp/deb/DEBIAN"
cp -a "$app/usr" "$tmp/deb/"
installed=$(du -sk "$app/usr" | cut -f1)
glibc=$(objdump -T "$tmp/binary" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
cat >"$tmp/deb/DEBIAN/control" <<CTRL
Package: auralismusic
Version: $version
Architecture: amd64
Section: sound
Priority: optional
Maintainer: sweetljk <174259232+sweetljk@users.noreply.github.com>
Homepage: https://github.com/sweetljk/AuralisMusic
Installed-Size: $installed
Depends: libc6 (>= ${glibc#GLIBC_}), libgcc-s1, libasound2 | libasound2t64, libpulse0, libdbus-1-3, libgl1, libegl1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, libxfixes3, libwayland-client0, libwayland-cursor0, libwayland-egl1, ca-certificates
Recommends: fontconfig, fonts-noto-cjk | fonts-wqy-microhei, xdg-desktop-portal, xdg-desktop-portal-gtk | xdg-desktop-portal-kde, gnome-keyring, xdg-utils
Description: Desktop music player with synchronized lyrics
 Play local and online tracks with timed lyrics, a queue, per-song tuning,
 a graphic equalizer, and desktop widgets on X11 and XWayland.
CTRL
dpkg-deb --root-owner-group -Zxz --build "$tmp/deb" "$tmp/$deb"
install -m755 "$pkg/AppRun" "$app/AppRun"
install -m644 "$pkg/LICENSE-runtime.txt" "$doc/"
cp "$pkg/$id.desktop" "$app/"
ln -s "usr/share/icons/hicolor/256x256/apps/$id.png" "$app/$id.png"
ln -s "$id.png" "$app/.DirIcon"

# AppImage/type2-runtime commit fedfad51acc2860b2916a1eef32ba4a500ff31ef
# Pin the digest. A changed continuous release must be reviewed before use.
sha=617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46
cache=${XDG_CACHE_HOME:-$HOME/.cache}/AuralisMusic
runtime=${APPIMAGE_RUNTIME:-$cache/runtime-x86_64-$sha}
verify() { [[ $(sha256sum "$1" | cut -d' ' -f1) == "$sha" ]]; }
if [[ ! -f "$runtime" ]]; then
    if $offline || [[ -n ${APPIMAGE_RUNTIME:-} ]]; then
        echo "Set APPIMAGE_RUNTIME to the pinned runtime-x86_64 binary." >&2
        exit 1
    fi
    curl -fsSL --retry 3 --max-time 120 https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64 -o "$tmp/runtime"
    verify "$tmp/runtime" || { echo "Unexpected AppImage runtime digest." >&2; exit 1; }
    install -Dm644 "$tmp/runtime" "$runtime"
fi
verify "$runtime" || { echo "Unexpected AppImage runtime digest." >&2; exit 1; }
mksquashfs "$app" "$tmp/payload" -noappend -no-progress -all-root -comp gzip -processors 4 > /dev/null
cat "$runtime" "$tmp/payload" >"$tmp/$image"
chmod 755 "$tmp/$image"
"$tmp/$image" --appimage-version
[[ $("$tmp/$image" --appimage-offset) == "$(stat -c%s "$runtime")" ]]

# An explicit allowlist excludes profiles, user data, caches and local tools.
{
    printf '%s\0' .gitignore .gitattributes Cargo.toml Cargo.lock build.rs build.ps1 build-linux.sh build-macos.sh LICENSE README.md THIRD-PARTY.txt
    find src assets scripts packaging -type f \( -name '*.rs' -o -name '*.rc' -o -name '*.ttf' -o -name '*.otf' -o -name '*.png' -o -name '*.txt' -o -name '*.ps1' -o -name '*.sh' -o -name '*.py' -o -name '*.desktop' -o -name '*.xml' -o -name '*.js' -o -name '*.plist' -o -name AppRun \) -print0
} | while IFS= read -r -d '' file; do
    # Some Windows mounts report every file as executable.
    case "$file" in
        *.sh|*/AppRun) mode=755 ;;
        *) mode=644 ;;
    esac
    install -Dm"$mode" -- "$file" "$tmp/source/$name/$file"
done
tar --sort=name --owner=0 --group=0 -C "$tmp/source" -czf "$tmp/$source" "$name"
install -m755 "$tmp/$image" "$out/"
install -m644 "$tmp/$deb" "$tmp/$source" "$out/"
(cd "$out"; sha256sum "$image" "$deb" "$source" >SHA256SUMS.txt; sha256sum -c SHA256SUMS.txt)
echo "$out"
