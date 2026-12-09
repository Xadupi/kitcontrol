#!/usr/bin/env bash
# Compile l'appli Android (Rust + egui, NativeActivity) et produit target/kitcontrol.apk.
#   packaging/android/build-apk.sh [--install]
set -euo pipefail
cd "$(dirname "$0")/../.."

SDK="${ANDROID_HOME:-$HOME/Android/Sdk}"
NDK_VERSION=27.2.12479018
PLATFORM=android-33
BUILD_TOOLS=34.0.0
export PATH="/usr/lib/jvm/java-17-openjdk/bin:$PATH"

if [ ! -d "$SDK/ndk/$NDK_VERSION" ] || [ ! -f "$SDK/platforms/$PLATFORM/android.jar" ] || [ ! -x "$SDK/build-tools/$BUILD_TOOLS/aapt2" ]; then
    echo "Installation des composants du SDK Android…"
    yes | "$SDK/cmdline-tools/latest/bin/sdkmanager" --sdk_root="$SDK" \
        "ndk;$NDK_VERSION" "platforms;$PLATFORM" "build-tools;$BUILD_TOOLS" >/dev/null || true
fi
rustup target add armv7-linux-androideabi >/dev/null 2>&1 || true

TC="$SDK/ndk/$NDK_VERSION/toolchains/llvm/prebuilt/linux-x86_64/bin"
BT="$SDK/build-tools/$BUILD_TOOLS"
JAR="$SDK/platforms/$PLATFORM/android.jar"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$TC/armv7a-linux-androideabi23-clang"
export CC_armv7_linux_androideabi="$TC/armv7a-linux-androideabi23-clang"
export AR_armv7_linux_androideabi="$TC/llvm-ar"

cargo build --release -p kitcontrol-android --lib --target armv7-linux-androideabi

B=target/apk
rm -rf "$B" && mkdir -p "$B/res" "$B/lib/armeabi-v7a"
"$BT/aapt2" compile --dir crates/android/res -o "$B/res/"
"$BT/aapt2" link -I "$JAR" --manifest crates/android/AndroidManifest.xml -o "$B/base.apk" "$B"/res/*.flat
cp target/armv7-linux-androideabi/release/libkitcontrol.so "$B/lib/armeabi-v7a/"
cp "$B/base.apk" "$B/unsigned.apk"
(cd "$B" && zip -q -r unsigned.apk lib)
"$BT/zipalign" -f -p 4 "$B/unsigned.apk" "$B/aligned.apk"
"$BT/apksigner" sign --ks packaging/android/kitcontrol.keystore --ks-pass pass:android \
    --ks-key-alias cle --out target/kitcontrol.apk "$B/aligned.apk"
echo "APK : $PWD/target/kitcontrol.apk"

[ "${1:-}" = "--install" ] && adb install -r target/kitcontrol.apk
exit 0
