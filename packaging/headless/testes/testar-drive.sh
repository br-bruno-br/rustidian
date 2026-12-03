#!/usr/bin/env bash
# Testa packaging/headless/nota-drive com um "rclone" de mentira que so grava os argumentos.
# Roda em Linux e no Git Bash:  bash packaging/headless/testes/testar-drive.sh
set -uo pipefail

AQUI="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DRIVE="$AQUI/../nota-drive"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

ARGS="$TMP/args.txt"
cat >"$TMP/rclone" <<FIM
#!/bin/sh
printf '%s\n' "\$@" > "$ARGS"
exit \${FAKE_RCLONE_CODIGO:-0}
FIM
chmod +x "$TMP/rclone"
export DRIVE_RCLONE="$TMP/rclone" DRIVE_COFRE="$TMP/cofre" DRIVE_REMOTO=gdrive DRIVE_PASTA=Notas

FALHAS=0
SAIDA=""
CODIGO=0
rodar() {
  rm -f "$ARGS"
  SAIDA="$(bash "$DRIVE" 2>&1)"
  CODIGO=$?
}
confere() {
  local desc="$1"
  shift
  if "$@"; then
    printf 'ok    %s\n' "$desc"
  else
    printf 'FALHA %s\n' "$desc"
    printf '      saida: %s\n' "$SAIDA"
    FALHAS=$((FALHAS + 1))
  fi
}
igual() { [ "$1" = "$2" ]; }
chamou() { [ -f "$ARGS" ]; }
nao_chamou() { [ ! -f "$ARGS" ]; }
tem_arg() { grep -qxF -- "$1" "$ARGS"; }

echo "== cofre que nao existe"
rodar
confere "sai 1" igual "$CODIGO" 1
confere "nao chamou o rclone" nao_chamou

echo "== cofre vazio, ou so com .rustidian/ e arquivos que nao sao .md"
mkdir -p "$TMP/cofre/.rustidian" "$TMP/cofre/.trash"
echo x >"$TMP/cofre/.rustidian/indice.md"
echo x >"$TMP/cofre/.trash/velha.md"
echo x >"$TMP/cofre/imagem.png"
rodar
confere "sai 1" igual "$CODIGO" 1
confere "nao chamou o rclone" nao_chamou

echo "== com uma nota"
mkdir -p "$TMP/cofre/Projetos"
echo "# oi" >"$TMP/cofre/Projetos/a.md"
rodar
confere "sai 0" igual "$CODIGO" 0
confere "chamou o rclone" chamou
confere "e um sync" igual "$(sed -n 1p "$ARGS")" sync
confere "da pasta do cofre" igual "$(sed -n 2p "$ARGS")" "$TMP/cofre"
confere "para gdrive:Notas" igual "$(sed -n 3p "$ARGS")" "gdrive:Notas"
confere "sem .rustidian/" tem_arg ".rustidian/**"
confere "sem .nota-*.tmp" tem_arg ".nota-*.tmp"
confere "--fast-list" tem_arg "--fast-list"
confere "--max-delete 50" bash -c "grep -qxF -- '--max-delete' '$ARGS' && grep -qxF 50 '$ARGS'"
confere "--backup-dir datado" grep -qE "^gdrive:Notas-apagadas/[0-9]{4}-[0-9]{2}-[0-9]{2}$" "$ARGS"

echo "== o rclone para por apagar demais (codigo 7)"
FAKE_RCLONE_CODIGO=7 rodar
confere "sai 7" igual "$CODIGO" 7
confere "explica" bash -c "[[ '$SAIDA' == *'mais de 50'* ]]"

echo "== pasta invalida"
DRIVE_PASTA=/Notas rodar
confere "sai 2" igual "$CODIGO" 2

echo
if [ "$FALHAS" -eq 0 ]; then
  echo "TUDO CERTO"
else
  echo "$FALHAS falha(s)"
  exit 1
fi
