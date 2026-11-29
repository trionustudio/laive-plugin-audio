#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="$(cargo metadata --no-deps --locked --format-version 1 |
  node -e 'const fs = require("fs"); const data = JSON.parse(fs.readFileSync(0,"utf8")); console.log(data.packages.find(pkg => pkg.name === "laive-server").version)')"
if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Versão de release inválida: $VERSION" >&2
  exit 1
fi
if [[ -n "${LAIVE_EXPECT_VERSION:-}" && "$LAIVE_EXPECT_VERSION" != "$VERSION" ]]; then
  echo "A tag $LAIVE_EXPECT_VERSION diverge da versão $VERSION do Cargo." >&2
  exit 1
fi

SIGNING=0
if [[ "${LAIVE_REQUIRE_SIGNING:-0}" == 1 ||
      -n "${LAIVE_MACOS_APP_IDENTITY:-}${LAIVE_MACOS_INSTALLER_IDENTITY:-}${LAIVE_NOTARY_KEY_PATH:-}${LAIVE_NOTARY_KEY_ID:-}${LAIVE_NOTARY_ISSUER:-}" ]]; then
  : "${LAIVE_MACOS_APP_IDENTITY:?Identidade Developer ID Application ausente}"
  : "${LAIVE_MACOS_INSTALLER_IDENTITY:?Identidade Developer ID Installer ausente}"
  : "${LAIVE_NOTARY_KEY_PATH:?Arquivo da chave da Apple ausente}"
  : "${LAIVE_NOTARY_KEY_ID:?ID da chave da Apple ausente}"
  : "${LAIVE_NOTARY_ISSUER:?Issuer da chave da Apple ausente}"
  SIGNING=1
fi

OUT_DIR="${LAIVE_OUTPUT_DIR:-$ROOT/dist/macos}"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/laive-macos.XXXXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
PAYLOAD="$STAGE/payload"
SCRIPTS="$STAGE/scripts"
APP_DIR="$PAYLOAD/Applications/Laive Audio Driver.app"
HAL_DIR="$PAYLOAD/Library/Audio/Plug-Ins/HAL"
PACKAGE_NAME="LaiveAudioDriver-${VERSION}-macOS.pkg"
STAGE_PKG="$STAGE/$PACKAGE_NAME"
OUT_PKG="$OUT_DIR/$PACKAGE_NAME"

echo "=== 1/4 Compilando interface Web (ui/dist) ==="
pushd "$ROOT/ui" >/dev/null
npm ci
npm run build
popd >/dev/null

echo "=== 2/4 Compilando motor laive-server (release) ==="
export MACOSX_DEPLOYMENT_TARGET=12.0
TARGET_DIR="$(cargo metadata --no-deps --locked --format-version 1 |
  node -e 'const fs = require("fs"); console.log(JSON.parse(fs.readFileSync(0,"utf8")).target_directory)')"
cargo build --locked --release -p laive-server --target aarch64-apple-darwin --target x86_64-apple-darwin

echo "=== 3/4 Compilando driver CoreAudio HAL (LaiveAudio.driver) ==="
chmod +x "$ROOT/drivers/macos-coreaudio/build-macos.sh"
"$ROOT/drivers/macos-coreaudio/build-macos.sh"

echo "=== 4/4 Empacotando instalador macOS (.pkg) ==="
mkdir -p \
  "$APP_DIR/Contents/MacOS" \
  "$APP_DIR/Contents/Resources/ui" \
  "$HAL_DIR" \
  "$SCRIPTS"

# Binario e UI dentro do .app
lipo -create \
  "$TARGET_DIR/aarch64-apple-darwin/release/laive-server" \
  "$TARGET_DIR/x86_64-apple-darwin/release/laive-server" \
  -output "$APP_DIR/Contents/Resources/laive-server"
lipo "$APP_DIR/Contents/Resources/laive-server" -verify_arch arm64 x86_64
chmod +x "$APP_DIR/Contents/Resources/laive-server"
cp -R "$ROOT/ui/dist/." "$APP_DIR/Contents/Resources/ui/"

# Launcher Mach-O: inicia o motor e mostra o painel em janela própria (WKWebView).
clang -fobjc-arc -O2 -Wall -Wextra \
  -arch arm64 -arch x86_64 -mmacosx-version-min=12.0 -framework AppKit -framework WebKit \
  "$ROOT/installer/LaiveAudioDriverLauncher.m" -o "$APP_DIR/Contents/MacOS/LaiveAudioDriver"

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
  <key>NSMicrophoneUsageDescription</key>
  <string>O Laive precisa acessar a entrada de áudio selecionada para capturar o sinal da mesa.</string>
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

PACKAGE_SIGN_ARGS=()
if (( SIGNING )); then
  AUDIO_ENTITLEMENTS="$STAGE/audio.entitlements"
  cat > "$AUDIO_ENTITLEMENTS" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>com.apple.security.device.audio-input</key>
  <true/>
</dict></plist>
EOF
  codesign --force --options runtime --timestamp --sign "$LAIVE_MACOS_APP_IDENTITY" \
    --entitlements "$AUDIO_ENTITLEMENTS" "$APP_DIR/Contents/Resources/laive-server"
  codesign --force --options runtime --timestamp --sign "$LAIVE_MACOS_APP_IDENTITY" \
    --entitlements "$AUDIO_ENTITLEMENTS" "$APP_DIR"
  codesign --force --options runtime --timestamp --sign "$LAIVE_MACOS_APP_IDENTITY" "$HAL_DIR/LaiveAudio.driver"
  codesign --verify --deep --strict "$APP_DIR"
  codesign --verify --strict "$HAL_DIR/LaiveAudio.driver"
  PACKAGE_SIGN_ARGS=(--sign "$LAIVE_MACOS_INSTALLER_IDENTITY")
else
  # Sem identidade Developer ID: assinatura ad-hoc (`-`) só para teste. O Apple Silicon não executa binário sem
  # assinatura, e o coreaudiod só considera carregar o driver HAL se o bundle estiver selado. Não é notarizado.
  codesign --force --sign - "$APP_DIR/Contents/Resources/laive-server"
  codesign --force --sign - "$APP_DIR"
  codesign --force --sign - "$HAL_DIR/LaiveAudio.driver"
  codesign --verify --deep --strict "$APP_DIR"
  codesign --verify --strict "$HAL_DIR/LaiveAudio.driver"
fi

# Bash 3.2 do macOS falha com `set -u` ao expandir array vazio: o `+` só expande quando há itens.
pkgbuild ${PACKAGE_SIGN_ARGS[@]+"${PACKAGE_SIGN_ARGS[@]}"} \
  --root "$PAYLOAD" \
  --scripts "$SCRIPTS" \
  --identifier "com.laive.audio.installer" \
  --version "$VERSION" \
  --install-location "/" \
  "$STAGE_PKG"

if (( SIGNING )); then
  pkgutil --check-signature "$STAGE_PKG"
  xcrun notarytool submit "$STAGE_PKG" \
    --key "$LAIVE_NOTARY_KEY_PATH" --key-id "$LAIVE_NOTARY_KEY_ID" \
    --issuer "$LAIVE_NOTARY_ISSUER" --wait
  xcrun stapler staple "$STAGE_PKG"
  xcrun stapler validate "$STAGE_PKG"
fi

mv "$STAGE_PKG" "$OUT_PKG"
echo "SUCESSO! Instalador macOS gerado: $OUT_PKG"
ls -lh "$OUT_PKG"
