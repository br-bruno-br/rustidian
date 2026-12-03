#!/usr/bin/env bash
# Testa packaging/headless/nota-atualizar sem systemd, sem rede e sem root: a "release" e uma pasta
# temporaria lida por curl com file://, o "nota" e um script de mentira e os comandos de
# reinicio, parada e saude sao trocados por funcoes que escrevem num log.
# Roda em Linux e no Git Bash:  bash packaging/headless/testes/testar-atualizador.sh
set -uo pipefail

AQUI="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ATUALIZAR="$AQUI/../nota-atualizar"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) export MSYS=winsymlinks:lnk ;; esac

REL="$TMP/release"
OPT="$TMP/opt"
BIN="$TMP/bin/nota"
LOG="$TMP/eventos.log"
mkdir -p "$REL" "$OPT" "$TMP/bin"
: >"$LOG"

# file:///C:/... no Windows, file:///tmp/... no Linux.
caminho_url() {
  local p
  p="$(cygpath -m "$1" 2>/dev/null || printf '%s' "$1")"
  case "$p" in /*) printf 'file://%s' "$p" ;; *) printf 'file:///%s' "$p" ;; esac
}

sha_de() { printf '%s' "$1" | sha256sum | cut -c1-40; }

# publicar <sha> <saude ok|ruim> <copias sim|nao> [normal|corrompido|nao-roda]
# Escreve a "release" como a CI: o binario e o SHA256SUMS primeiro, o BUILD por ultimo.
publicar() {
  local sha="$1" saude="$2" copias="$3" modo="${4:-normal}"
  {
    echo '#!/bin/sh'
    echo "# SHA=$sha SAUDE=$saude COPIAS=$copias"
    if [ "$modo" = nao-roda ]; then
      echo 'exit 1'
    else
      echo 'case "$1" in'
      echo "  --version) echo \"nota $sha\"; exit 0 ;;"
      if [ "$copias" = sim ]; then
        echo '  --ajuda|--help) echo "comandos: estado, copias restaurar"; exit 0 ;;'
        echo '  copias) if [ "$2" = --json ]; then'
        echo '      echo '"'"'[{"id":"20261203-020000_antes-de-restaurar","data":"x","build":"antes-de-restaurar","tamanho":1,"arquivos":["sync.redb"]},{"id":"20261203-010000_0.1.6+aaaaaaaaaaaa","data":"x","build":"0.1.6+aaaaaaaaaaaa","tamanho":1,"arquivos":["sync.redb"]}]'"'"
        echo '      exit 0; fi'
        echo "    echo \"restaurou \$* (de $sha)\" >> \"$LOG\"; exit 0 ;;"
      else
        echo '  --ajuda|--help) echo "comandos: estado"; exit 0 ;;'
      fi
      echo 'esac'
      echo 'exit 2'
    fi
  } >"$REL/nota-linux-x86_64"
  (cd "$REL" && sha256sum nota-linux-x86_64 >SHA256SUMS)
  if [ "$modo" = corrompido ]; then
    printf '\n# adulterado depois do SHA256SUMS\n' >>"$REL/nota-linux-x86_64"
  fi
  printf '%s\n' "$sha" >"$REL/BUILD"
}

export ATUALIZAR_URL ATUALIZAR_OPT="$OPT" ATUALIZAR_BIN="$BIN" ATUALIZAR_COMO="" \
  ATUALIZAR_ESTADO="$TMP/estado" ATUALIZAR_COFRE="$TMP/cofre" ATUALIZAR_ESPERA=2 ATUALIZAR_PASSO=1 \
  ATUALIZAR_MANTER=3
ATUALIZAR_URL="$(caminho_url "$REL")"
export LOG
export ATUALIZAR_REINICIAR='echo reiniciou >> "$LOG"'
export ATUALIZAR_PARAR='echo parou >> "$LOG"'
# Saude de mentira: o binario em <OPT>/atual diz se esta bem.
export ATUALIZAR_SAUDE='grep -q "SAUDE=ok" "$ATUALIZAR_OPT/atual/nota"'

FALHAS=0
SAIDA=""
CODIGO=0
rodar() {
  SAIDA="$(bash "$ATUALIZAR" 2>&1)"
  CODIGO=$?
}
confere() { # confere <descricao> <comando de teste...>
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
instalado() { basename "$(readlink "$OPT/atual" 2>/dev/null)" 2>/dev/null; }
conta() { grep -c "^$1" "$LOG" || true; }
igual() { [ "$1" = "$2" ]; }
contem() { [[ "$SAIDA" == *"$1"* ]]; }
existe() { [ -e "$1" ]; }
nao_existe() { [ ! -e "$1" ]; }

A="$(sha_de a)"
B="$(sha_de b)"
C="$(sha_de c)"
D="$(sha_de d)"
E="$(sha_de e)"
F="$(sha_de f)"
G="$(sha_de g)"
H="$(sha_de h)"
I="$(sha_de i)"

echo "== sem rede: o BUILD nao vem"
ATUALIZAR_URL="$(caminho_url "$TMP/nao-existe")" rodar
confere "sai 0 e avisa" igual "$CODIGO" 0
confere "disse que nao leu o BUILD" contem "nao consegui ler o BUILD"
confere "nada foi instalado" nao_existe "$OPT/atual"

echo "== primeira instalacao (A)"
publicar "$A" ok nao
rodar
confere "sai 0" igual "$CODIGO" 0
confere "A esta instalada" igual "$(instalado)" "$A"
confere "o binario ficou em versoes/A/nota" existe "$OPT/versoes/$A/nota"
confere "o BIN aponta para atual/nota" igual "$(readlink "$BIN")" "$OPT/atual/nota"
confere "o servico foi reiniciado uma vez" igual "$(conta reiniciou)" 1
confere "nenhuma pasta temporaria sobrou" bash -c "! ls -d '$OPT'/.baixando.* >/dev/null 2>&1"

echo "== sem mudanca"
: >"$LOG"
rodar
confere "sai 0" igual "$CODIGO" 0
confere "sem barulho nenhum" igual "$SAIDA" ""
confere "nao reiniciou" igual "$(conta reiniciou)" 0

echo "== atualizacao boa (B)"
publicar "$B" ok nao
rodar
confere "sai 0" igual "$CODIGO" 0
confere "B esta instalada" igual "$(instalado)" "$B"
confere "reiniciou uma vez" igual "$(conta reiniciou)" 1
confere "A continua guardada" existe "$OPT/versoes/$A/nota"
confere "disse que atualizou" contem "atualizado"

echo "== SHA-256 errado (C): nao troca"
: >"$LOG"
publicar "$C" ok nao corrompido
rodar
confere "sai 1" igual "$CODIGO" 1
confere "continua B" igual "$(instalado)" "$B"
confere "nao reiniciou" igual "$(conta reiniciou)" 0
confere "nao instalou C" nao_existe "$OPT/versoes/$C"
confere "disse que o SHA nao confere" contem "SHA-256"

echo "== binario que nao roda (D): nao troca"
publicar "$D" ok nao nao-roda
rodar
confere "sai 1" igual "$CODIGO" 1
confere "continua B" igual "$(instalado)" "$B"
confere "nao reiniciou" igual "$(conta reiniciou)" 0

echo "== versao que falha a saude (E), anterior sem 'copias restaurar': volta e marca ruim"
: >"$LOG"
publicar "$E" ruim nao
rodar
confere "sai 1" igual "$CODIGO" 1
confere "voltou para B" igual "$(instalado)" "$B"
confere "reiniciou duas vezes (a nova e a volta)" igual "$(conta reiniciou)" 2
confere "parou o servico antes de voltar" igual "$(conta parou)" 1
confere "E esta em ruins" grep -qx "$E" "$OPT/ruins"
confere "E foi apagada de versoes" nao_existe "$OPT/versoes/$E"
confere "avisou que nao ha 'copias restaurar'" contem "nao tem 'nota copias restaurar'"
confere "nao restaurou dados" igual "$(conta restaurou)" 0
confere "o BIN ainda funciona" bash -c "'$BIN' --version | grep -q '$B'"

echo "== versao marcada ruim (E): nao tenta de novo"
: >"$LOG"
rodar
confere "sai 0" igual "$CODIGO" 0
confere "sem barulho" igual "$SAIDA" ""
confere "nao reiniciou" igual "$(conta reiniciou)" 0
confere "continua B" igual "$(instalado)" "$B"

echo "== boa com 'copias restaurar' (F), depois uma ruim (G): restaura os dados"
publicar "$F" ok sim
rodar
confere "F instalada" igual "$(instalado)" "$F"
: >"$LOG"
publicar "$G" ruim sim
rodar
confere "sai 1" igual "$CODIGO" 1
confere "voltou para F" igual "$(instalado)" "$F"
confere "restaurou os dados com o nota de F" igual "$(conta restaurou)" 1
confere "restaurou com --cofre e --estado" grep -q -- "--cofre $TMP/cofre --estado $TMP/estado" "$LOG"
confere "restaurou a copia mais nova que nao e antes-de-restaurar" grep -q -- "restaurar 20261203-010000_0.1.6+aaaaaaaaaaaa --cofre" "$LOG"
ORDEM="$(awk '{print $1}' "$LOG" | tr '\n' ' ')"
confere "ordem: reiniciou, parou, restaurou, reiniciou" igual "$ORDEM" "reiniciou parou restaurou reiniciou "

echo "== poda: so as 3 versoes mais novas"
publicar "$H" ok sim
rodar
publicar "$I" ok sim
rodar
confere "I instalada" igual "$(instalado)" "$I"
confere "ficaram 3 versoes" igual "$(ls -1 "$OPT/versoes" | wc -l | tr -d ' ')" 3
confere "a atual e a anterior estao entre elas" bash -c "[ -e '$OPT/versoes/$I' ] && [ -e '$OPT/versoes/$H' ]"

echo
if [ "$FALHAS" -eq 0 ]; then
  echo "TUDO CERTO"
else
  echo "$FALHAS falha(s)"
  exit 1
fi
