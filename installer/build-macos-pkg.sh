#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${LAIVE_VERSION:-0.1.0}"
STAGE="$ROOT/dist/macos-stage"
PAYLOAD="$STAGE/payload"
SCRIPTS="$STAGE/scripts"
APP_DIR="$PAYLOAD/Applications/Laive Audio Driver.app"
HAL_DIR="$PAYLOAD/Library/Audio/Plug-Ins/HAL"
OUT_PKG="$ROOT/dist/LaiveAudioDriver-${VERSION}-macOS.pkg"

echo "=== 1/4 Compilando interface Web (ui/dist) ==="
pushd "$ROOT/ui" >/dev/null
if [[ -f package-lock.json ]]; then
  npm ci
else
  npm install
fi
npm run build
popd >/dev/null

echo "=== 2/4 Compilando motor laive-server (release) ==="
pushd "$ROOT" >/dev/null
cargo build --release -p laive-server
popd >/dev/null

echo "=== 3/4 Compilando driver CoreAudio HAL (LaiveAudio.driver) ==="
chmod +x "$ROOT/drivers/macos-coreaudio/build-macos.sh"
"$ROOT/drivers/macos-coreaudio/build-macos.sh"

echo "=== 4/4 Empacotando instalador macOS (.pkg) ==="
rm -rf "$STAGE"
mkdir -p \
  "$APP_DIR/Contents/MacOS" \
  "$APP_DIR/Contents/Resources/ui" \
  "$HAL_DIR" \
  "$SCRIPTS" \
  "$ROOT/dist"

# Binario e UI dentro do .app
cp "$ROOT/target/release/laive-server" "$APP_DIR/Contents/Resources/laive-server"
chmod +x "$APP_DIR/Contents/Resources/laive-server"
cp -R "$ROOT/ui/dist/." "$APP_DIR/Contents/Resources/ui/"

# Launcher do app: sobe o laive-server (se nao estiver rodando) e abre o painel
cat > "$APP_DIR/Contents/MacOS/LaiveAudioDriver" << 'EOF'
#!/usr/bin/env bash
set -euo pipefail
RES_DIR="$(cd "$(dirname "$0")/../Resources" && pwd)"
LOG_DIR="$HOME/Library/Logs/LaiveAudioDriver"
mkdir -p "$LOG_DIR"

if ! pgrep -x "laive-server" >/dev/null 2>&1; then
  nohup "$RES_DIR/laive-server" >"$LOG_DIR/server.log" 2>&1 &
  for _ in $(seq 1 30); do
    if curl -fsS http://127.0.0.1:7320/api/info >/dev/null 2>&1; then
      break
    fi
    sleep 0.2
  done
fi

open "http://localhost:7320"
EOF
chmod +x "$APP_DIR/Contents/MacOS/LaiveAudioDriver"

cat > "$APP_DIR/Contents/Info.plist" << EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>pt-BR</string>
  <key>CFBundleDisplayName</key>
  <string>Laive Audio Driver</string>
  <key>CFBundleExecutable</key>
  <string>LaiveAudioDriver</string>
  <key>CFBundleIdentifier</key>
  <string>com.laive.audio.app</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Laive Audio Driver</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>1</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
</dict>
</plist>
EOF

# Driver CoreAudio HAL
cp -R "$ROOT/drivers/macos-coreaudio/build/LaiveAudio.driver" "$HAL_DIR/LaiveAudio.driver"

# Script postinstall: garante permissoes do driver HAL e reinicia coreaudiod
cat > "$SCRIPTS/postinstall" << 'EOF'
#!/usr/bin/env bash
set -euo pipefail
HAL="/Library/Audio/Plug-Ins/HAL/LaiveAudio.driver"
if [[ -d "$HAL" ]]; then
  chown -R root:wheel "$HAL"
  chmod -R 755 "$HAL"
fi
killall -9 coreaudiod >/dev/null 2>&1 || true
exit 0
EOF
chmod +x "$SCRIPTS/postinstall"

pkgbuild \
  --root "$PAYLOAD" \
  --scripts "$SCRIPTS" \
  --identifier "com.laive.audio.installer" \
  --version "$VERSION" \
  --install-location "/" \
  "$OUT_PKG"

echo "SUCESSO! Instalador macOS gerado: $OUT_PKG"
ls -lh "$OUT_PKG"
