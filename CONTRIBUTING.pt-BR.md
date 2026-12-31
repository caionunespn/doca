# Como contribuir com a Doca

[English](CONTRIBUTING.md)

Obrigado por ajudar. Relatos de problema, ideias, traduções e código são bem-vindos, em português ou inglês.

## Contar um problema ou dar uma ideia

Abra uma [issue](https://github.com/caionunespn/doca/issues). Num problema, diga a versão (botão direito na dock, **Sobre a Doca**), o que você fez, o que aconteceu e o que esperava. Em problema visual, contam os monitores, a escala e a posição da dock, então um print ajuda. Esconda antes o que for particular.

Problema de segurança vai [por aqui, em particular](https://github.com/caionunespn/doca/security/advisories/new), e não numa issue.

## Antes de escrever código

- **Correção pequena:** abra direto um pull request.
- **Recurso novo ou mudança visual:** abra uma issue primeiro, para ninguém gastar um fim de semana em algo que não vai entrar.

A [Arquitetura](docs/ARCHITECTURE.pt-BR.md) explica como as partes se encaixam.

## Preparar o computador

Você precisa do Windows 11 de 64 bits e do [Rust](https://rustup.rs) estável. Serve qualquer uma destas ferramentas:

- `x86_64-pc-windows-msvc`, com as ferramentas de C++ do Visual Studio. É a das checagens no GitHub e a das versões publicadas.
- `x86_64-pc-windows-gnullvm`, com o llvm-mingw no PATH.

```sh
git clone https://github.com/caionunespn/doca
cd doca
cargo test --workspace
```

## Ver funcionando

Quase toda parte tem um exemplo que abre só ela, com dados inventados, e fecha sozinho:

```sh
cargo run -p doca-dock --example dock -- 10
cargo run -p doca-launchpad --example launchpad -- 10
cargo run -p doca-panel --example panel
```

O comentário no alto de cada arquivo em `crates/*/examples` lista as opções.

Para abrir a Doca inteira, saia antes da instalada: só uma fica aberta, e a segunda fecha sem avisar. Depois:

```sh
cargo run -p doca -- --ao-lado --segundos 60
```

`--ao-lado` deixa a barra do Windows à vista e não grava suas configurações. `--segundos` fecha a Doca depois desse tempo. Se algum dia a barra do Windows não voltar, rode `cargo run -p doca -- --restaurar`.

## Regras que não mudam

- **A barra do Windows sempre volta**, falhe o que falhar.
- **O que é particular fica particular.** O que a pessoa copia, digita ou recebe de notificação nunca vai para disco, log ou rede. A única exceção é o widget de notas, que fica num arquivo no próprio computador. Isso vale para a saída dos testes.
- **Só `update` usa a internet**, e só para falar com o GitHub.
- **Sem administrador e sem código injetado** em outros programas.
- **Nada de código GPL**, nem adaptado. A Doca é MIT. Diga no pull request de onde veio qualquer código emprestado.
- **Nunca travar a thread da interface.** O que demora, como disco, chamadas COM a outros programas ou decodificar imagem, vai em outra thread.

## Estilo

- Código e comentários em inglês. Os nomes gravados no `config.json` continuam em português, com `#[serde(rename)]`: mudar um perderia o que a pessoa já configurou.
- O comentário diz o porquê, em uma linha, quando o código não consegue mostrar.
- Faça o mínimo que funciona por inteiro. Nada de opção ou camada para depois.
- Lógica com decisão ganha um teste pequeno. O que só dá para ver ganha um exemplo.
- Dependência nova precisa de um bom motivo.

## Traduzir

Os textos ficam no código em português, dentro de `t("…")` ou `tf("… {}", …)`. Cada arquivo em `crates/i18n/texts` tem uma das outras línguas: uma linha com `> ` e o texto em português e, na de baixo, a tradução.

- Para corrigir uma tradução, mude essa linha. Não precisa saber Rust.
- Mantenha cada `{}`, que vira um nome ou número. Se a língua pedir outra ordem, numere todos, como em `{2} {1}`. `\n` é uma quebra de linha.
- Texto novo entra em todos os arquivos. `cargo test -p doca-i18n` lista o que falta.
- Para ver, rode um exemplo com `DOCA_LANG`. No PowerShell: `$env:DOCA_LANG = "de-DE"; cargo run -p doca-dock --example dock -- 10 settings`.
- Língua nova entra também em `LANGUAGES` e `of_language`, em `crates/i18n/src/lib.rs`, em `Language`, em `crates/types`, e em `installer/doca.iss`.

A maior parte dessas traduções ainda não foi revista por quem fala a língua, então correções são muito bem-vindas.

## Abrir o pull request

Rode o mesmo que as checagens:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings -A clippy::type_complexity
cargo test --workspace --locked
```

Alguns testes mostram algo na tela, como uma notificação ou outra área de trabalho, e só rodam a pedido:
`cargo test -p doca-notices -- --ignored` e `cargo test -p doca -- --ignored`.

Depois envie uma branch para o seu fork e abra o pull request. O modelo pergunta o que muda, como você conferiu e algumas coisas de segurança; ponha print ou vídeo se mudar o que se vê. O CodeRabbit comenta sozinho e pode errar: responda quando discordar. Quem decide e junta é uma pessoa.

Ao contribuir, você concorda que seu código saia sob a [licença MIT](LICENSE).
