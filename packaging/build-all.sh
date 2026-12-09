#!/usr/bin/env bash
# Construit tout KitControl et ses paquets dans dist/ :
#   .deb (Debian/Ubuntu), .rpm (Fedora), .pkg.tar.zst (Arch), setup.exe + .zip (Windows), .apk (Android)
#
#   packaging/build-all.sh            tout
#   packaging/build-all.sh linux      seulement Linux (+ APK)
#   packaging/build-all.sh windows    seulement Windows (+ APK)
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
QUOI="${1:-tout}"
export PATH="$HOME/.cargo/bin:$PATH"
TOOLS="$HOME/.cache/kitcontrol-tools"
mkdir -p dist "$TOOLS"

etape() { printf '\n\033[1;34m==> %s\033[0m\n' "$*"; }

etape "Tests"
cargo test --release -q -p kitcontrol-common -p kitcontrol

etape "Appli Android (APK)"
packaging/android/build-apk.sh
cp target/kitcontrol.apk "dist/kitcontrol-$VERSION.apk"

if [ "$QUOI" != windows ]; then
    etape "Binaires Linux"
    cargo build --release -p kitcontrol -p kitcontrol-admin

    etape "Paquet Debian/Ubuntu (.deb)"
    cargo deb -p kitcontrol --no-build -o dist/ 2>&1 | grep -v "does not match the pattern" || true

    etape "Paquet Fedora (.rpm)"
    command -v cargo-generate-rpm >/dev/null || cargo install cargo-generate-rpm
    cargo generate-rpm -p crates/server -o dist/

    if command -v makepkg >/dev/null; then
        etape "Paquet Arch (.pkg.tar.zst)"
        (cd packaging/linux && PKGDEST="$ROOT/dist" BUILDDIR="$ROOT/target/makepkg" makepkg -f --nodeps >/dev/null)
    else
        echo "makepkg absent : pas de paquet Arch (construit à part sur la CI)"
    fi
fi

if [ "$QUOI" != linux ]; then
    etape "Binaires Windows"
    rustup target add x86_64-pc-windows-gnu >/dev/null 2>&1 || true
    cargo build --release --target x86_64-pc-windows-gnu -p kitcontrol -p kitcontrol-admin

    etape "Préparation Windows"
    if [ ! -f "$TOOLS/platform-tools-windows.zip" ]; then
        curl -sSL -o "$TOOLS/platform-tools-windows.zip" \
            https://dl.google.com/android/repository/platform-tools-latest-windows.zip
    fi
    # OpenGL logiciel (Mesa llvmpipe) : secours des réglages sans pilote OpenGL 2.0 (VM, RDP…)
    MESA=26.3.1
    if [ ! -f "$TOOLS/mesa-$MESA.7z" ]; then
        curl -sSL -o "$TOOLS/mesa-$MESA.7z" \
            "https://github.com/pal1000/mesa-dist-win/releases/download/$MESA/mesa3d-$MESA-release-msvc.7z"
    fi
    S=target/windows-stage
    rm -rf "$S" && mkdir -p "$S/icons" "$S/platform-tools" "$S/mesa"
    7z e -y -bso0 "$TOOLS/mesa-$MESA.7z" -o"$S/mesa" x64/opengl32.dll x64/libgallium_wgl.dll
    cp target/x86_64-pc-windows-gnu/release/kitcontrol.exe target/x86_64-pc-windows-gnu/release/kitcontrol-admin.exe "$S/"
    cp icons/* "$S/icons/"
    cp "$S/kitcontrol-admin.exe" "$S/mesa/"
    cp target/kitcontrol.apk "$S/"
    unzip -q -j "$TOOLS/platform-tools-windows.zip" \
        platform-tools/adb.exe platform-tools/AdbWinApi.dll platform-tools/AdbWinUsbApi.dll -d "$S/platform-tools"
    for t in 16 32 48 256; do rsvg-convert -w $t -h $t icons/kitcontrol.svg -o "target/ico-$t.png"; done
    # Image latérale de l'installeur (164×314, BMP 24 bits)
    sed -e "s#ICONE#data:image/svg+xml;base64,$(base64 -w0 icons/kitcontrol.svg)#" -e "s#VERSION#$VERSION#" packaging/windows/installeur-cote.svg > target/installeur-cote.svg
    rsvg-convert target/installeur-cote.svg -o target/installeur-cote.png
    python3 -c 'import sys; from PIL import Image; Image.open(sys.argv[1]).convert("RGB").save(sys.argv[2])' \
        target/installeur-cote.png target/installeur-cote.bmp
    python3 packaging/windows/make_ico.py "$S/kitcontrol.ico" target/ico-{16,32,48,256}.png

    etape "Archive portable Windows (.zip)"
    rm -f "dist/kitcontrol-$VERSION-windows-x64.zip"
    (cd "$S" && zip -q -r "$ROOT/dist/kitcontrol-$VERSION-windows-x64.zip" .)

    etape "Installeur Windows (setup.exe)"
    command -v makensis >/dev/null || { echo "makensis introuvable (Arch : sudo pacman -S nsis)"; exit 1; }
    makensis -V2 -DVERSION="$VERSION" -DSTAGE="$ROOT/$S" -DOUT="$ROOT/dist/kitcontrol-$VERSION-setup.exe" packaging/windows/kitcontrol.nsi
fi

etape "Terminé"
ls -lh dist/
