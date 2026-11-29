#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
OUT="$DIR/build/LaiveAudio.driver"

rm -rf "$OUT"
mkdir -p "$OUT/Contents/MacOS"
cp "$DIR/Info.plist" "$OUT/Contents/Info.plist"

echo "Compilando LaiveAudio.driver (Universal arm64 + x86_64)..."
clang -bundle -O2 -Wall -Wextra \
  -arch arm64 -arch x86_64 \
  -mmacosx-version-min=12.0 \
  -framework CoreAudio -framework CoreFoundation \
  -o "$OUT/Contents/MacOS/LaiveAudio" \
  "$DIR/LaiveAudioDriver.c"

echo "Bundle gerado em: $OUT"
