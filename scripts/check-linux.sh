#!/usr/bin/env bash
# Reproducible Linux tests. All keypresses, account entries, windows and
# sound routes are confined to throw-away desktop and audio sessions.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
ui=false
formats=false
for opt in "$@"; do
    case "$opt" in
        --ui) ui=true ;;
        --formats) formats=true ;;
        --offline) export CARGO_NET_OFFLINE=true ;;
        *) echo "Usage: bash scripts/check-linux.sh [--offline] [--formats] [--ui]" >&2; exit 2 ;;
    esac
done
for tool in dbus-run-session xvfb-run xdotool xcompmgr openbox gnome-keyring-daemon pactl pulseaudio python3; do
    command -v "$tool" >/dev/null || { echo "Missing tool: $tool" >&2; exit 2; }
done
python3 -c 'import dbus, gi'
cargo test --locked --no-run
if $ui; then
    python3 -c 'import Xlib'
    command -v parec >/dev/null || { echo "Missing tool: parec" >&2; exit 2; }
    cargo build --locked
fi

mkdir -p qa
export results
results=$(mktemp -d "$PWD/qa/linux-XXXXXXXX")
echo "Test results: $results"
if $formats; then
    case_dir="$results"
    export AURALISMUSIC_TEST_MEDIA="$case_dir/formats"
    mkdir -p "$AURALISMUSIC_TEST_MEDIA"
    while read -r name codec rate channels; do
        ffmpeg -nostdin -hide_banner -loglevel error -n -f lavfi -i anullsrc=r=44100:cl=mono \
            -t 21.6 -ac "$channels" -ar "$rate" -c:a "$codec" -metadata title=音频格式测试 \
            -metadata artist=AuralisMusic "$AURALISMUSIC_TEST_MEDIA/$name"
    done <<'FORMATS'
lossless.flac flac 96000 2
mpeg.mp3 libmp3lame 44100 2
mpeg4.m4a aac 44100 2
raw.aac aac 48000 2
vorbis.ogg libvorbis 48000 2
apple.m4a alac 44100 2
aiff.aiff pcm_s16be 44100 1
stereo.wav pcm_s24le 48000 2
mono.wav pcm_s16le 44100 1
FORMATS
    cargo test --locked format_matrix -- --ignored --nocapture
fi

export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
export XDG_RUNTIME_DIR
XDG_RUNTIME_DIR=$(mktemp -d /tmp/auralis-test-XXXXXXXX)
trap 'rm -rf -- "$XDG_RUNTIME_DIR"' EXIT
export HOME="$XDG_RUNTIME_DIR/home" XDG_DATA_HOME="$XDG_RUNTIME_DIR/data"
export XDG_CONFIG_HOME="$XDG_RUNTIME_DIR/config" XDG_CACHE_HOME="$XDG_RUNTIME_DIR/cache"
mkdir -m700 "$HOME" "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
unset WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY DBUS_SESSION_BUS_ADDRESS XDG_SESSION_TYPE GNOME_KEYRING_CONTROL WINIT_X11_SCALE_FACTOR
export PULSE_SERVER="unix:$XDG_RUNTIME_DIR/auralis-native"
export LIBGL_ALWAYS_SOFTWARE=1 GALLIUM_DRIVER=llvmpipe LP_NUM_THREADS=4 AURALIS_BACKEND=x11
export AURALISMUSIC_TEST_PULSE=isolated AURALISMUSIC_TEST_UNPLUG=1 AURALISMUSIC_TEST_MPRIS=isolated
export ui
xvfb-run -a -s "-screen 0 1920x1080x24 +extension GLX +extension Composite +extension RENDER" \
    dbus-run-session -- bash -seu -o pipefail <<'SESSION'
export AURALISMUSIC_TEST_X11="$DISPLAY"
trap 'jobs -p | xargs -r kill 2>/dev/null || true' EXIT
pulseaudio -n --daemonize=no --exit-idle-time=-1 --disable-shm=yes --use-pid-file=no \
    --load="module-native-protocol-unix socket=$XDG_RUNTIME_DIR/auralis-native auth-anonymous=true" \
    --load="module-null-sink sink_name=alpha sink_properties=device.description=Alpha" \
    --load="module-null-sink sink_name=beta sink_properties=device.description=Beta" >"$results/pulse.log" 2>&1 &
openbox >"$results/wm.log" 2>&1 &
xcompmgr -n >"$results/compositor.log" 2>&1 &
python3 scripts/linux/mpris.py >"$results/mpris.log" 2>&1 &
for _ in $(seq 1 80); do
    if grep -q ready "$results/mpris.log" && pactl info >/dev/null 2>&1; then break; fi
    sleep .1
done
grep -q ready "$results/mpris.log"
pactl list short sinks
printf '%s' 'isolated-qa' | gnome-keyring-daemon --unlock --components=secrets >"$results/keyring.log"
cargo test --offline --locked linux_ -- --ignored --test-threads=1 --nocapture
echo 'pcm.!default { type null }' > "$XDG_RUNTIME_DIR/null.conf"
PULSE_SERVER="unix:$XDG_RUNTIME_DIR/unavailable" ALSA_CONFIG_PATH="$XDG_RUNTIME_DIR/null.conf" \
    cargo test --offline --locked alsa_fallback -- --ignored --nocapture
if "$ui"; then
    unset AURALIS_BACKDROP
    python3 -B scripts/linux/glass.py "$CARGO_TARGET_DIR/debug/AuralisMusic" "$results/glass"
    python3 scripts/linux/continuity.py "$CARGO_TARGET_DIR/debug/AuralisMusic"
    export case_dir="$results/ui"
    mkdir -p "$case_dir/audio"
    cp assets/logo.png "$case_dir/audio/cover.png"
    python3 - <<'PY'
import os, pathlib, wave
root = pathlib.Path(os.environ["case_dir"])
for name, secs in [("audio/AuralisMusic - 晚风与星光.wav", 115), ("AuralisMusic - 夜航.wav", 9)]:
    with wave.open(str(root / name), "wb") as audio:
        audio.setparams((1, 2, 44100, 0, "NONE", ""))
        audio.writeframes(bytes(secs * 44100 * 2))
PY
    cat >"$case_dir/audio/AuralisMusic - 晚风与星光.lrc" <<'LRC'
[00:00.00]界面测试第一行
[00:02.10]正在检查歌词高亮
[00:05.00]点击歌词定位到第五秒
[00:07.50]检查滚动和行间距
[00:10.00]当前使用无声样本
[00:12.50]测试暂停和恢复
[00:15.00]播放进度与频谱
[00:19.00]检查桌面歌词
[00:22.00]检查封面和标题
[00:26.00]检查音量和设备
LRC
    timeout 195 "$CARGO_TARGET_DIR/debug/AuralisMusic" --smoke "$case_dir" >"$results/ui.log" 2>&1
    if grep '^FAIL' "$case_dir/checks.txt" || ! grep '^PASS  finish ' "$case_dir/checks.txt"; then
        echo "UI tests failed. See $case_dir/checks.txt" >&2
        exit 1
    fi
    echo "PASS $(grep -c '^PASS' "$case_dir/checks.txt") UI checks"
    for scale in 1 1.25 1.5; do
        WINIT_X11_SCALE_FACTOR="$scale" python3 scripts/linux/overlays.py \
            "$CARGO_TARGET_DIR/debug/AuralisMusic" "$case_dir/audio" "$results/overlays-$scale"
    done
fi
SESSION
