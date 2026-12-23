#!/bin/bash
# Builds everything from source and packs the app into dist/.
#
#   scripts/build.sh [--no-test]
#
# Needs Xcode (or its command line tools), CMake 3.20+, Python 3 and Rust with
# the targets aarch64-apple-darwin and x86_64-apple-darwin.
#
# Environment: SIGN_IDENTITY  a "Developer ID Application" identity (default: ad hoc)
set -euo pipefail
cd "$(dirname "$0")/.."

generator="Unix Makefiles"
mkdir -p build
command -v ninja >/dev/null && generator=Ninja
cmake -S . -B build/release -G "$generator" -DCMAKE_BUILD_TYPE=Release >build/configure.log ||
    { cat build/configure.log; exit 1; }
cmake --build build/release --parallel "$(sysctl -n hw.ncpu)"
[[ "${1:-}" == --no-test ]] || ctest --test-dir build/release --output-on-failure --parallel 4

rm -rf dist
scripts/package.sh build/release dist

app="dist/G-code Quick Look.app"
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
ditto -c -k --norsrc --noextattr --keepParent "$app" "dist/GCodeQuickLook-$version.zip"
(cd dist && shasum -a 256 "GCodeQuickLook-$version.zip" | tee SHA256SUMS)
