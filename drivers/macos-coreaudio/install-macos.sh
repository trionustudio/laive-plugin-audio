#!/usr/bin/env bash
set -euo pipefail

if [[ $EUID -ne 0 ]]; then
  echo "Execute com sudo: sudo ./install-macos.sh"
  exit 1
fi

DIR="$(cd "$(dirname "$0")" && pwd)"
BUNDLE="$DIR/build/LaiveAudio.driver"
TARGET="/Library/Audio/Plug-Ins/HAL/LaiveAudio.driver"

if [[ ! -d "$BUNDLE" ]]; then
  echo "Bundle não encontrado. Rode ./build-macos.sh primeiro."
  exit 1
fi

rm -rf "$TARGET"
cp -R "$BUNDLE" "$TARGET"
chown -R root:wheel "$TARGET"

echo "Reiniciando coreaudiod..."
killall -9 coreaudiod || true
echo "Pronto! O dispositivo 'Laive Audio' já está disponível no OBS Studio e no macOS."
