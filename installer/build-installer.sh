#!/usr/bin/env bash
# Builds WinApril-Setup-x64.exe on Linux: Inno Setup under Wine in a throwaway container.
# Usage: installer/build-installer.sh <WinApril-portable.zip> [out-dir]
# Set KEEP=1 to keep the container (name in CONTAINER) for installer/test-installer.sh.
set -euo pipefail
zip=$(realpath "${1:?usage: build-installer.sh <portable.zip> [out-dir]}")
here=$(cd "$(dirname "$0")" && pwd)
out=$(mkdir -p "${2:-$here/../dist}" && cd "${2:-$here/../dist}" && pwd)
name=${CONTAINER:-winapril-installer}
inno=innosetup-6.7.4.exe
work=$(mktemp -d "${TMPDIR:-$HOME/.cache}/winapril-iss.XXXXXX")
cleanup() {
  rm -rf "$work"
  [ "${KEEP:-0}" = 1 ] || docker rm -f "$name" >/dev/null 2>&1 || true
}

docker run -d --name "$name" -e WINEDEBUG=-all -e WINEDLLOVERRIDES=winedbg.exe=d ubuntu:24.04 sleep 7200 >/dev/null
trap cleanup EXIT
curl -fsSL -o "$work/$inno" "https://github.com/jrsoftware/issrc/releases/download/is-6_7_4/$inno"
echo "a549929319f9120716677c685535ca4671e4b937b5fdc87e2585f32d8eb30e8c  $work/$inno" | sha256sum -c - >/dev/null

docker exec "$name" bash -c 'export DEBIAN_FRONTEND=noninteractive; dpkg --add-architecture i386; apt-get update -qq >/dev/null &&
  apt-get install -y -qq --no-install-recommends wine wine64 wine32:i386 xvfb xauth unzip >/dev/null 2>&1; mkdir -p /work/out'
docker cp "$work/$inno" "$name:/work/$inno"
docker cp "$zip" "$name:/work/payload.zip"
docker cp "$here/WinApril.iss" "$name:/work/WinApril.iss"
docker cp "$here/../host/assets/winapril.ico" "$name:/work/winapril.ico"
docker cp "$here/Vietnamese.isl" "$name:/work/Vietnamese.isl"
docker exec "$name" bash -c 'set -e; cd /work; unzip -q payload.zip -d payload
  xvfb-run -a wine '"$inno"' /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER "/DIR=C:\\inno"; wineserver -w
  xvfb-run -a wine "C:\\inno\\ISCC.exe" /DPayload=Z:\\work\\payload\\WinApril /OZ:\\work\\out Z:\\work\\WinApril.iss'
docker cp "$name:/work/out/WinApril-Setup-x64.exe" "$out/WinApril-Setup-x64.exe"
(cd "$out" && sha256sum WinApril-Setup-x64.exe | tee WinApril-Setup-x64.exe.sha256)
