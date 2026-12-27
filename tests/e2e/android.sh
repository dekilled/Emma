#!/usr/bin/env bash
# Roda dentro do emulador do GitHub: instala o APK de teste e percorre o critério de pronto.
set -euxo pipefail
here=$(cd "$(dirname "$0")" && pwd)
pkg=app.lumna.harness
open_app() {
  adb shell am start -W -n $pkg/.MainActivity
  for _ in $(seq 60); do
    pid=$(adb shell pidof $pkg || true)
    if [ -n "$pid" ] && adb shell cat /proc/net/unix | grep -q "webview_devtools_remote_$pid"; then break; fi
    sleep 1
  done
  adb forward tcp:9222 "localabstract:webview_devtools_remote_$pid"
}
python3 "$here/mock.py" & mock=$!
finish() {
  code=$?
  set +e
  adb logcat -d > logcat.txt
  adb exec-out screencap -p > telas/android-final.png
  if [ $code -ne 0 ]; then
    echo "processo do app: $(adb shell pidof $pkg)"
    adb shell cat /proc/net/unix | grep devtools
    adb shell dumpsys activity activities | grep -E "ResumedActivity|mFocusedApp"
    grep -iE "lumna|RustStd|panicked|AndroidRuntime|DEBUG  *:|chromium|tombstone" logcat.txt | cut -c1-400 | tail -150
  fi
  kill $mock
}
trap finish EXIT
mkdir -p telas
adb install -r "$1"
adb shell pm grant $pkg android.permission.POST_NOTIFICATIONS || true
open_app
SHOTS=telas/criar node "$here/cdp.mjs" criar http://127.0.0.1:9222 http://10.0.2.2:8099
adb shell am force-stop $pkg
open_app
SHOTS=telas/reabrir node "$here/cdp.mjs" reabrir http://127.0.0.1:9222 http://10.0.2.2:8099
echo "Android: tudo certo"
