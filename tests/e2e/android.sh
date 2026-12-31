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
    adb shell top -b -n 1 -m 12
    adb shell cat /proc/net/unix | grep devtools
    adb shell dumpsys activity activities | grep -E "ResumedActivity|mFocusedApp"
    # Uma janela do sistema por cima (como "não está respondendo") para os quadros da tela do app.
    adb shell dumpsys window | grep -E "mCurrentFocus|mObscuringWindow|Application Not Responding"
    # Onde cada linha do app está parada: diz se travou o app ou o desenho do emulador.
    pid=$(adb shell pidof $pkg)
    adb root; sleep 3; adb wait-for-device
    adb shell kill -3 $pid; sleep 5
    echo "=== pilhas"
    adb shell 'cat /data/anr/$(ls -t /data/anr | head -1)' > telas/pilhas.txt
    # Só o caminho de cada linha: quem está no meio de algo e quem está à toa.
    grep -E '^"|^  (at|native:|- waiting|- locked)' telas/pilhas.txt | sed -E 's/ pc [0-9a-f]+ +[^ ]*\// /; s/ \(BuildId.*//' | cut -c1-170 |
      awk '/^"/{n=0} {if (n++ < 26) print}' | grep -vE 'libart|binder:' | head -900
    echo "=== fim das pilhas"
    grep -E "ANR in|relaunch|Killing .*:$pkg/|has died|Not responding|Displayed app.lumna" logcat.txt | tail -20
    grep -iE "lumna|RustStd|panicked|AndroidRuntime|DEBUG  *:|chromium|tombstone" logcat.txt | grep -vE "AppsFilter|SystemServerTiming|ActivityManagerTiming|AppWidgetServiceImpl" | cut -c1-400 | tail -150
  fi
  kill $mock
}
trap finish EXIT
mkdir -p telas
# O WebView 113 desta imagem fica preso à fonte do Google Play Services, e o Android fecha o app quando ele reinicia.
# O defeito é do WebView antigo (corrigido no 118) e o Lumna não usa o Play Services, então ele sai de cena.
adb shell pm disable-user --user 0 com.google.android.gms
adb install -r "$1"
# A pergunta do sistema cobriria a tela no meio do roteiro.
adb shell pm grant $pkg android.permission.RECORD_AUDIO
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
# Travar só de vez em quando também é travar: abre a frio várias vezes.
for n in $(seq 12); do
  # As duas travadas vistas foram com o app recém-instalado, então metade começa sem dados.
  adb shell am force-stop $pkg
  if [ $((n % 2)) = 0 ]; then
    adb shell pm clear $pkg
    adb shell appops set $pkg MANAGE_EXTERNAL_STORAGE allow
  fi
  open_app
  SHOTS=telas/repetido node "$here/cdp.mjs" reinstalado android:$pkg http://10.0.2.2:8099
  echo "abertura $n: ok"
done
# Mudar fonte e zoom com o app aberto não pode recriar a tela.
adb logcat -c
adb shell settings put system font_scale 1.3
sleep 3
adb shell wm density 200
sleep 3
SHOTS=telas/fonte node "$here/cdp.mjs" aberto android:$pkg http://10.0.2.2:8099
if adb logcat -d | grep "relaunch.*$pkg"; then echo "o Android recriou a tela"; exit 1; fi
echo "Android: tudo certo"
