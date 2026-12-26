#!/usr/bin/env bash
# Publica a versão que está em Cargo.toml: bash instalador/publicar.sh <notas.md>
# Roda no computador de quem tem a chave de assinatura, que não vai para o GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
notas=${1:?uso: publicar.sh <notas.md>}
chave=${DOCA_CHAVE:-$HOME/.doca/chave-de-publicacao.txt}
versao=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
iscc=$(cygpath "$LOCALAPPDATA")/Programs/Inno\ Setup\ 6/ISCC.exe

falta() { echo "publicar: $1" >&2; exit 1; }
[ -s "$notas" ] || falta "sem notas em $notas"
[ -s "$chave" ] || falta "sem a chave em $chave"
grep -q "#define Versao \"$versao\"" instalador/doca.iss || falta "doca.iss não está na $versao"
git fetch -q origin main
[ -z "$(git status --porcelain)" ] || falta "há mudanças sem commit"
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || falta "isto não é a main do GitHub"
! gh release view "v$versao" >/dev/null 2>&1 || falta "a $versao já foi publicada"

cargo test --workspace --locked
cargo build --release --locked -p doca
"$iscc" //Q instalador/doca.iss
instalador=target/instalador/Doca-Setup-$versao.exe
cargo run -q --locked -p doca-atualizacao --example assina -- publicar "$(cygpath -m "$chave")" "$versao" "$instalador" > target/instalador/atualizacao.txt
gh release create "v$versao" "$instalador" target/instalador/atualizacao.txt --target "$(git rev-parse HEAD)" --title "Doca $versao" --notes-file "$notas"
