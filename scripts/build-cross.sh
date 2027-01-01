#!/usr/bin/env bash
# Linux cross build (llvm-mingw, x86_64-pc-windows-gnullvm). Assembles dist/WinApril.
# Needs: LLVM_MINGW, QT_TARGET (llvm-mingw_64), QT_HOST (gcc_64), LIBMPV_DLL. See BUILD.md.
set -euo pipefail
: "${LLVM_MINGW:?}" "${QT_TARGET:?}" "${QT_HOST:?}" "${LIBMPV_DLL:?}"
root=$(cd "$(dirname "$0")/.." && pwd)
build=${BUILD_DIR:-$root/build}
dist=$root/dist/WinApril
triple=x86_64-pc-windows-gnullvm
export PATH="$PATH:$LLVM_MINGW/bin"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
export CC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang
export CXX_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang++
export AR_x86_64_pc_windows_gnullvm=llvm-ar
export RC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-windres
export BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnullvm="--target=x86_64-w64-windows-gnu --sysroot=$LLVM_MINGW/x86_64-w64-mingw32 -isystem $LLVM_MINGW/x86_64-w64-mingw32/include -resource-dir $("$LLVM_MINGW/bin/clang" -print-resource-dir)"

echo "cf0c240d16cb0c0761c700e9f1ba0a93f0722b77e2241b6521c1cd625665d069  $LIBMPV_DLL" | sha256sum -c - >/dev/null

cargo_build() { (cd "$root/$1" && CARGO_TARGET_DIR="$build/$1" cargo build --release --locked --target $triple "${@:2}"); }
cargo_build winrust -p topbar -p rust-explorer
cargo_build engine -p frame-tools
cargo_build host

export GIT_HASH=26f9fc30
cmake -S "$root/flameshot" -B "$build/flameshot" -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=AMD64 \
  -DCMAKE_C_COMPILER="$LLVM_MINGW/bin/x86_64-w64-mingw32-clang" \
  -DCMAKE_CXX_COMPILER="$LLVM_MINGW/bin/x86_64-w64-mingw32-clang++" \
  -DCMAKE_RC_COMPILER="$LLVM_MINGW/bin/x86_64-w64-mingw32-windres" \
  -DCMAKE_PREFIX_PATH="$QT_TARGET" -DCMAKE_FIND_ROOT_PATH="$LLVM_MINGW/x86_64-w64-mingw32;$QT_TARGET" \
  -DCMAKE_FIND_ROOT_PATH_MODE_PROGRAM=NEVER -DCMAKE_FIND_ROOT_PATH_MODE_LIBRARY=ONLY \
  -DCMAKE_FIND_ROOT_PATH_MODE_INCLUDE=ONLY -DCMAKE_FIND_ROOT_PATH_MODE_PACKAGE=ONLY \
  -DQT_HOST_PATH="$QT_HOST" -DWINAPRIL_MANAGED=ON
cmake --build "$build/flameshot"

rm -rf "$dist"
mkdir -p "$dist"/{shell,engine,licenses} "$dist"/capture/{translations,platforms,styles,iconengines,imageformats}
cp "$build/host/$triple/release/WinApril.exe" "$dist/"
cp "$build/host/$triple/release/WinAprilNative.exe" "$dist/"
cp "$root/browser/DEPENDENCIES.txt" "$dist/licenses/WinApril-dependencies.txt"
cp -R "$root/browser/extension" "$root/browser/native.json" "$root/browser/ODM-LICENSE.txt" "$dist/"
cp "$build/winrust/$triple/release/"{topbar,rust-explorer}.exe "$dist/shell/"
cp "$build/engine/$triple/release/frame-tools.exe" "$dist/engine/"
cp "$LIBMPV_DLL" "$dist/engine/libmpv-2.dll"
loader=$(find "$build/engine/$triple/release/build" -path '*/out/x64/WebView2Loader.dll' | head -1)
cp "$loader" "$dist/engine/"

exe=$(find "$build/flameshot" -name flameshot.exe | head -1)
cp "$exe" "$dist/capture/"
cp "$QT_TARGET/bin/"Qt6{Core,Gui,Widgets,Network,Svg}.dll "$dist/capture/"
for p in platforms/qwindows styles/qmodernwindowsstyle iconengines/qsvgicon imageformats/{qsvg,qico,qjpeg,qgif}; do
  cp "$QT_TARGET/plugins/$p.dll" "$dist/capture/$p.dll"
done
cp "$LLVM_MINGW/x86_64-w64-mingw32/bin/"{libc++,libunwind}.dll "$dist/capture/"
cp "$build/flameshot/src/"Internationalization_{vi,en}.qm "$dist/capture/translations/"

cp "$root/LICENSE" "$root/NOTICE.md" "$dist/"
cp "$root/rid/LICENSE" "$dist/licenses/RID-MIT.txt"
cp "$root/host/assets/tools/LICENSE.txt" "$dist/licenses/Fluent-System-Icons-MIT.txt"
cp "$root/winrust/LICENSE-MIT" "$dist/licenses/WinRust-MIT.txt"
cp "$root/winrust/LICENSE-APACHE" "$dist/licenses/WinRust-Apache-2.0.txt"
cp "$root/engine/THIRD_PARTY_NOTICES.txt" "$dist/licenses/frame-rust-THIRD_PARTY_NOTICES.txt"
cp "$build/flameshot/_deps/kdsingleapplication-src/LICENSE.txt" "$dist/licenses/KDSingleApplication.txt"
cp "$build/flameshot/_deps/qtcolorwidgets-src/COPYING" "$dist/licenses/QtColorWidgets-COPYING.txt"
cp "$LLVM_MINGW/LICENSE.TXT" "$dist/licenses/llvm-mingw.txt"
cp "$root"/installer/licenses/*.txt "$dist/licenses/"
cp "$root/winrust/vendor/rust-glass/LICENSE-MIT" "$dist/licenses/rust-glass-MIT.txt"
python3 "$root/scripts/release-notices.py" "$dist/licenses"
revision=${SOURCE_REVISION:-$(git -C "$root" rev-parse HEAD)}
[[ $revision =~ ^[0-9a-f]{40}$ ]]
cat > "$dist/licenses/SOURCES.txt" <<EOF
WinApril 0.10.0 source and build instructions
https://github.com/hptprobook/Winrust-custom/tree/$revision
https://github.com/hptprobook/Winrust-custom/archive/$revision.zip
See BUILD.md, scripts/build-cross.sh and installer/build-installer.sh.
Rust dependencies: see Cargo-NOTICES.txt for individual source archives.
Qt 6.8.3 (Qt Company and contributors): https://download.qt.io/archive/qt/6.8/6.8.3/single/qt-everywhere-src-6.8.3.tar.xz
Qt Color Widgets: https://gitlab.com/mattbas/Qt-Color-Widgets/-/tree/5d52e907e50dc88cf969b41cea44665ff6c475b1
KDSingleApplication: https://github.com/KDAB/KDSingleApplication/tree/v1.2.1
mpv: https://github.com/mpv-player/mpv/tree/af46702b0501c33c3affee36bd0b2ea871528b83
FFmpeg: https://github.com/FFmpeg/FFmpeg/tree/0fdbea2f6
LGPL build recipes: https://github.com/zhongfly/mpv-winbuild/tree/4b2acbd735cb8ed6501fdcd910e152a84221163f
Build: https://github.com/zhongfly/mpv-winbuild/releases/tag/2026-12-19-af46702b05
WebView2 SDK: https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47
EOF
echo "Assembled: $dist"
