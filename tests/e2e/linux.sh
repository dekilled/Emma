#!/usr/bin/env bash
# Abre o app de verdade no Linux e percorre o critério de pronto, com o modelo simulado.
# Uso: dbus-run-session -- xvfb-run -a -s "-screen 0 1280x860x24" tests/e2e/linux.sh caminho/do/lumna
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
export LUMNA_BIN=$(realpath "$1") SHOTS=${SHOTS:-/tmp/lumna-telas}
export HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d)
unset HTTPS_PROXY HTTP_PROXY https_proxy http_proxy
chmod 700 "$XDG_RUNTIME_DIR"; mkdir -p "$SHOTS"
echo -n teste | gnome-keyring-daemon --unlock --components=secrets >/dev/null 2>&1; sleep 1
python3 "$here/mock.py" & mock=$!
tauri-driver & driver=$!
trap 'kill $mock $driver' EXIT
sleep 2
timeout 90 python3 "$here/linux.py" criar
sleep 2
timeout 150 python3 "$here/linux.py" reabrir
grep -q "A maré subiu" "$(find "$HOME" -path '*O Farol/capitulos/01.md')"
test -f "$(find "$HOME" -path '*O Farol/Fichas/O Farol/personagem - Lívia.md')"
if grep -rq sk-gui-teste "$HOME/.local/share/app.lumna.harness"; then echo "a chave vazou para o disco"; exit 1; fi
sleep 1
# Pasta de teste, criada por este roteiro: só os projetos ficam.
rm -rf "$HOME/.local/share/app.lumna.harness"
timeout 60 python3 "$here/linux.py" reinstalado
echo "Linux: tudo certo"
