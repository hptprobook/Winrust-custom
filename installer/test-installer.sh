#!/usr/bin/env bash
# Install, upgrade and uninstall checks in Wine, inside the container kept by
# `KEEP=1 build-installer.sh`. Never run against a real Windows desktop.
# Usage: installer/test-installer.sh [container]
# Copy an earlier release's installer to /work/old-setup.exe in the container to also check the
# in-app update from it.
set -euo pipefail
name=${1:-winapril-installer}

docker exec -i "$name" bash -c 'cat > /work/test.sh' <<'EOF'
export WINEPREFIX=/tmp/wp-test WINEDEBUG=-all
setup=/work/out/WinApril-Setup-x64.exe
run_key='HKCU\Software\Microsoft\Windows\CurrentVersion\Run'
fail=0
check() { local label=$1; shift; if "$@" >/dev/null 2>&1; then echo "PASS $label"; else echo "FAIL $label"; fail=1; fi; }
not() { ! "$@"; }
rm -rf "$WINEPREFIX" && wineboot -i >/dev/null 2>&1; wineserver -w
users=$(ls -d $WINEPREFIX/drive_c/users/*/ | grep -v Public | head -1)
data=$users/AppData/Roaming/WinApril
menu="$users/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/WinApril"
run_value() { wine reg query "$run_key" /v WinApril 2>/dev/null | grep -q WinApril.exe; }
running() { pgrep -f "$1" >/dev/null; }
install() { timeout 300 wine $setup /VERYSILENT /SUPPRESSMSGBOXES /NORESTART "$@"; }
uninstall() {
  timeout 300 wine "$1/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG='Z:\work\uninstall.log'
  for i in $(seq 1 120); do [ -e "$1/unins000.exe" ] || break; sleep 1; done; sleep 2
}
same_files() { diff -r -x 'unins000.*' /work/payload/WinApril "$1"; }

echo "== 1. fresh install, defaults (English)"
install /LANG=en; check "exit code 0" test $? = 0
app=$users/AppData/Local/Programs/WinApril
check "files equal the release payload" same_files "$app"
check "desktop shortcut" test -e "$users/Desktop/WinApril.lnk"
check "Start Menu shortcut" test -e "$menu/WinApril.lnk"
check "no autostart by default" not run_value
check "no settings written" not test -e "$data/settings.ini"
uninstall "$app"
check "uninstall removes the program" not test -e "$app/WinApril.exe"
check "uninstall removes the shortcuts" not test -e "$users/Desktop/WinApril.lnk"

echo "== 2. chosen folder, autostart, Vietnamese"
app=$WINEPREFIX/drive_c/Apps/WinApril
install /LANG=vi '/DIR=C:\Apps\WinApril' /TASKS=desktopicon,autostart; check "exit code 0" test $? = 0
check "installed in the chosen folder" same_files "$app"
check "autostart entry" run_value
check "settings say autostart=true" grep -q '^autostart=true' "$data/settings.ini"

echo "== 3. upgrade while the app and its bar run"
printf 'autostart=true\r\ntaskbar=winapril\r\nvolume=37\r\n' > "$data/settings.ini"
echo mine > "$app/my-file.txt"
(cd "$app" && wine WinApril.exe >/dev/null 2>&1 &); sleep 12
check "app is running before" running 'WinApril\.exe'
running 'topbar\.exe' && echo "info: topbar.exe runs" || echo "info: topbar.exe not running in Wine"
install /LOG='Z:\work\upgrade.log'; check "exit code 0" test $? = 0
sleep 2
check "installer asked the app to close" grep -q 'asking the running app to close' /work/upgrade.log
check "app is closed after" not running 'WinApril\.exe'
check "bar is closed after" not running 'topbar\.exe'
check "same folder reused, files equal" diff -r -x "unins000.*" -x my-file.txt /work/payload/WinApril "$app"
check "settings kept" grep -q '^volume=37' "$data/settings.ini"
check "user file kept" test -e "$app/my-file.txt"

echo "== 4. uninstall while the app runs"
(cd "$app" && wine WinApril.exe >/dev/null 2>&1 &); sleep 12
check "app is running before" running 'WinApril\.exe'
uninstall "$app"
check "uninstaller asked the app to close" grep -q 'asking the running app to close' /work/uninstall.log
check "app restore ran before removal" grep -q -- '--restore ended with code 0' /work/uninstall.log
check "no process left" not running 'WinApril\.exe|topbar\.exe|rust-explorer\.exe|frame-tools\.exe'
check "program removed" not test -e "$app/WinApril.exe"
check "autostart entry removed" not run_value
check "settings kept" grep -q '^volume=37' "$data/settings.ini"
check "user file kept" test -e "$app/my-file.txt"
if [ -f /work/old-setup.exe ]; then
  echo "== 5. in-app update from the earlier release"
  app=$WINEPREFIX/drive_c/Apps/Update
  setup=/work/old-setup.exe install '/DIR=C:\Apps\Update'; check "earlier release installed" test $? = 0
  printf 'volume=37\r\nlanguage=en\r\ntaskbar=winapril\r\ngithub_client_id=Iv1.test\r\nskipped_version=0.3.0\r\n' > "$data/settings.ini"
  echo not-a-token > "$data/github.dat"
  printf '{"version":1,"entries":["C:\\\\pics\\\\a.png"]}' > "$data/library.json"
  printf 'keep=me\r\n' > "$data/capture.ini"
  cp "$data/library.json" /work/library.before; cp "$data/capture.ini" /work/capture.before
  (cd "$app" && wine WinApril.exe >/dev/null 2>&1 &); sleep 12
  check "earlier app is running" running 'WinApril\.exe'
  timeout 300 wine $setup /SILENT /SP- /NORESTART /WINAPRILUPDATE /LOG='Z:\work\update.log'; check "exit code 0, with no question left open" test $? = 0
  sleep 15
  check "earlier app was asked to close" grep -q 'asking the running app to close' /work/update.log
  check "new files in place" diff -r -x "unins000.*" /work/payload/WinApril "$app"
  check "WinApril opened again" running 'WinApril\.exe'
  check "wallpaper library kept" cmp /work/library.before "$data/library.json"
  check "capture settings kept" cmp /work/capture.before "$data/capture.ini"
  check "volume kept" grep -q '^volume=37' "$data/settings.ini"
  check "language kept" grep -q '^language=en' "$data/settings.ini"
  check "skipped version kept" grep -q '^skipped_version=0.3.0' "$data/settings.ini"
  check "client ID dropped" not grep -q github_client_id "$data/settings.ini"
  check "old sign-in file removed" not test -e "$data/github.dat"
  uninstall "$app"
  check "program removed" not test -e "$app/WinApril.exe"
fi
wineserver -k
[ $fail = 0 ] && echo ALL PASS || echo SOME FAILED
exit $fail
EOF
docker exec "$name" bash -c 'xvfb-run -a bash /work/test.sh'
