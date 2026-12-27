#!/usr/bin/env bash
# Roda dentro do emulador do GitHub: instala o APK de teste e percorre o critério de pronto.
set -euxo pipefail
here=$(cd "$(dirname "$0")" && pwd)
pkg=app.lumna.emma
open_app() {
  adb shell am start -W -n $pkg/app.lumna.harness.MainActivity
  for _ in $(seq 60); do
    pid=$(adb shell pidof $pkg || true)
    if [ -n "$pid" ] && adb shell cat /proc/net/unix | grep -q "webview_devtools_remote_$pid"; then break; fi
    sleep 1
  done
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
    # Uma janela do sistema por cima (como "não está respondendo") para os quadros da tela do app.
    adb shell dumpsys window | grep -E "mCurrentFocus|mObscuringWindow|Application Not Responding"
    grep -E "ANR in|Not responding|Displayed app.lumna" logcat.txt | tail -20
    grep -iE "lumna|RustStd|panicked|AndroidRuntime|DEBUG  *:|chromium|tombstone" logcat.txt | grep -vE "AppsFilter|SystemServerTiming|ActivityManagerTiming|AppWidgetServiceImpl" | cut -c1-400 | tail -150
  fi
  kill $mock
}
trap finish EXIT
mkdir -p telas
adb install -r "$1"
adb shell pm grant $pkg android.permission.POST_NOTIFICATIONS || true
# O mesmo que tocar em "Liberar acesso" e permitir na tela do Android.
adb shell appops set $pkg MANAGE_EXTERNAL_STORAGE allow
open_app
SHOTS=telas/criar node "$here/cdp.mjs" criar android:$pkg http://10.0.2.2:8099
adb shell am force-stop $pkg
open_app
SHOTS=telas/reabrir node "$here/cdp.mjs" reabrir android:$pkg http://10.0.2.2:8099
docs="/sdcard/Documents/Lumna/O Farol"
adb shell "cat '$docs/capitulos/01.md'" | grep -q "A maré subiu"
adb shell "cat '$docs/Fichas/O Farol/personagem - Lívia.md'" | grep -q Faroleira
# Desinstalar apaga o banco, mas a pasta fica e o projeto volta inteiro.
adb uninstall $pkg
adb install "$1"
adb shell appops set $pkg MANAGE_EXTERNAL_STORAGE allow
open_app
SHOTS=telas/reinstalado node "$here/cdp.mjs" reinstalado android:$pkg http://10.0.2.2:8099
echo "Android: tudo certo"
