#!/usr/bin/env bash
# Hardware checks are opt-in. The UI uses a new profile in the QA directory.
set -euo pipefail
cd -- "$(dirname -- "$0")/../.."
if [[ "$(uname -s)" != Darwin ]]; then
    echo "The native runtime checks require macOS." >&2
    exit 2
fi
export MACOSX_DEPLOYMENT_TARGET=12.0
audio=false
keychain=false
ui=false
for arg in "$@"; do
    case "$arg" in
        --offline) export CARGO_NET_OFFLINE=true ;;
        --audio) audio=true ;;
        --keychain) keychain=true ;;
        --ui) ui=true ;;
        *) echo "Usage: bash scripts/macos/check-runtime.sh [--audio] [--keychain] [--ui] [--offline]" >&2; exit 2 ;;
    esac
done
cargo test --locked macos -- --test-threads=1
if $audio; then
    cargo test --locked macos_playback -- --ignored --nocapture --test-threads=1
fi
if $keychain; then
    cargo test --locked macos_keyring_roundtrip -- --ignored --nocapture --test-threads=1
fi
if $ui; then
    mkdir -p qa
    report=$(mktemp -d "$PWD/qa/macos-ui-XXXXXXXX")
    echo "UI test profile and screenshots: $report"
    mkdir "$report/audio"
    cp assets/logo.png "$report/audio/cover.png"
    python3 - "$report" <<'PY'
import sys, wave
from pathlib import Path
root = Path(sys.argv[1])
for name, duration in [("audio/AuralisMusic - 晚风与星光.wav", 115), ("AuralisMusic - 夜航.wav", 9)]:
    with wave.open(str(root / name), "wb") as f:
        f.setparams((1, 2, 44100, 0, "NONE", ""))
        f.writeframes(bytes(duration * 44100 * 2))
PY
    cat >"$report/audio/AuralisMusic - 晚风与星光.lrc" <<'LRC'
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
    cargo run --locked -- --smoke "$report"
    if grep '^FAIL' "$report/checks.txt" || ! grep -q '^PASS  finish ' "$report/checks.txt"; then
        echo "UI test did not pass. Check $report/checks.txt" >&2
        exit 1
    fi
    echo "PASS $(grep -c '^PASS' "$report/checks.txt") UI checks"
fi
