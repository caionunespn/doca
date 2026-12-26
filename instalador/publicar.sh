#!/usr/bin/env bash
# Publica a versão que está em Cargo.toml, em dois passos:
#   bash instalador/publicar.sh compilar      o GitHub testa, compila e deixa uma release em rascunho
#   bash instalador/publicar.sh <notas.md>    confere o instalador do rascunho, assina a atualização e publica
# O segundo roda no computador de quem tem a chave de assinatura, que não vai para o GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
pedido=${1:?uso: publicar.sh compilar | publicar.sh <notas.md>}
repo=caionunespn/doca
chave=${DOCA_CHAVE:-$HOME/.doca/chave-de-publicacao.txt}
versao=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

falta() { echo "publicar: $1" >&2; exit 1; }
grep -q "#define Versao \"$versao\"" instalador/doca.iss || falta "doca.iss não está na $versao"
git fetch -q origin main
[ -z "$(git status --porcelain)" ] || falta "há mudanças sem commit"
commit=$(git rev-parse HEAD)
[ "$commit" = "$(git rev-parse origin/main)" ] || falta "isto não é a main do GitHub"

if [ "$pedido" = compilar ]; then
  ! gh release view "v$versao" -R "$repo" >/dev/null 2>&1 || falta "a v$versao já existe, publicada ou em rascunho"
  gh workflow run instalador.yml -R "$repo" --ref main
  echo "Acompanhe em https://github.com/$repo/actions/workflows/instalador.yml"
  exit
fi

[ -s "$pedido" ] || falta "sem notas em $pedido"
[ -s "$chave" ] || falta "sem a chave em $chave"
[ "$(gh release view "v$versao" -R "$repo" --json isDraft -q .isDraft)" = true ] || falta "a v$versao não está em rascunho; rode antes: publicar.sh compilar"

pasta=$(mktemp -d)
trap 'rm -rf "$pasta"' EXIT
nome=Doca-Setup-$versao.exe
gh release download "v$versao" -R "$repo" -p "$nome" -D "$pasta"
# Só passa o que o nosso workflow compilou, no GitHub, a partir exatamente deste commit da main.
gh attestation verify "$pasta/$nome" -R "$repo" --signer-workflow "$repo/.github/workflows/instalador.yml" \
  --source-ref refs/heads/main --source-digest "$commit" --deny-self-hosted-runners
cargo run -q --locked -p doca-atualizacao --example assina -- publicar "$(cygpath -m "$chave")" "$versao" "$(cygpath -m "$pasta/$nome")" > "$pasta/atualizacao.txt"
gh release upload "v$versao" "$pasta/atualizacao.txt" -R "$repo" --clobber
gh release edit "v$versao" -R "$repo" --notes-file "$pedido" --draft=false --latest
