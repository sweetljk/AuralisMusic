#!/usr/bin/env bash
# Native macOS build. Cross-platform source files and existing releases are left untouched.
set -euo pipefail
cd -- "$(dirname -- "$0")"
if [[ "$(uname -s)" != Darwin ]]; then
    echo "Run build-macos.sh on macOS with Xcode Command Line Tools." >&2
    exit 2
fi
for tool in cargo python3 xcrun lipo codesign hdiutil; do
    command -v "$tool" >/dev/null || { echo "Missing tool: $tool" >&2; exit 2; }
done
export MACOSX_DEPLOYMENT_TARGET=12.0
export SDKROOT
SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"
exec python3 scripts/macos/build.py "$@"
