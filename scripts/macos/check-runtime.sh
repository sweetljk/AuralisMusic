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
    cargo run --locked -- --smoke "$report"
    if grep '^FAIL' "$report/checks.txt" || ! grep -q '^PASS  finish ' "$report/checks.txt"; then
        echo "UI test did not pass. Check $report/checks.txt" >&2
        exit 1
    fi
    echo "PASS $(grep -c '^PASS' "$report/checks.txt") UI checks"
fi
