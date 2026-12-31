# Doca: regras para quem faz uma parte

Uma barra de baixo para o Windows 11 em Rust, parecida com a dock do Mac: vidro no centro, ícones que
crescem sob o ponteiro, fixados e abertos com um pontinho embaixo, uma ilha menor à direita com relógio,
rede, volume e bateria, e um launchpad próprio (tela cheia de aplicativos com busca). O Explorer continua
rodando; a barra dele fica escondida e a nossa ocupa o lugar.

## Regras
- Mexa só na pasta da sua crate. Não edite o `Cargo.toml` da raiz, `types`, nem as crates dos outros.
  O `Cargo.toml` da sua crate pode ganhar dependências que já estejam em `[workspace.dependencies]`.
- As assinaturas públicas são o contrato: não mude. Se faltar algo, diga no relatório.
- Nomes e comentários em inglês; os gravados no `config.json` não mudam. Comentário só para o porquê que o código não mostra, em uma linha.
- Texto que a pessoa lê passa por `doca_i18n::{t, tf}` e entra nas traduções.
- O mínimo que funciona por inteiro. Sem opção, camada ou recurso que ninguém pediu.
- `compose`, `motion` e `shapes` vêm do Smooth (MIT/Apache) e podem ser usadas e lidas. O resto do Smooth é
  GPL: não abra, não procure e não copie, nem do GitHub nem da pasta temporária.
- Rede só em `update` (a loja só consulta o GitHub quando a pessoa a abre), sem injetar em outros processos, sem admin. Gancho de teclado só em `hotkeys`; área de transferência
  só em `clipboard`; notificações só em `notices`; cada um com o consentimento da pessoa. Nada disso vai para
  log, saída, print ou relatório: teste com dados que você mesmo criou.
- Nunca esconda a barra de tarefas real, nunca encerre processo que você não iniciou, nunca feche, minimize ou
  mova janelas do usuário: há alguém usando o computador. Teste só com janelas que você criou.
- Toda chamada ao Windows que pode falhar é tratada; nada de `unwrap` em resultado do sistema.
- Compile só a sua crate: `cargo test -p doca-<parte>` e `cargo check -p doca-<parte> --examples`. A pasta
  `target` é dividida com os outros, então "Blocking waiting for file lock" é normal. Não rode `cargo clean`
  nem `--release`. Use o Bash com timeout de 600000.
- Lógica com decisão tem teste pequeno. O que só dá para ver rodando ganha um exemplo em `examples/`, que
  encerra sozinho em poucos segundos.
- Não faça commit.

## O que já existe para reaproveitar
- `dock` e `launchpad` já resolvem janela sem cópia, DPI, tema, vidro com os "Efeitos de transparência"
  desligados (que é o caso desta máquina: o desfoque ao vivo sai preto), menu nativo escuro e molas. Veja como
  fazem e siga o mesmo desenho visual: `crates/dock/src/{pane,painting,wallpaper,menu}.rs`,
  `crates/launchpad/src/{background,ambience}.rs`. Precisando do mesmo código, copie o mínimo para a sua crate.
- Prints das telas prontas em `%TEMP%/doca-dock/*.png` e `%TEMP%/doca-launchpad/*.png`.
- `crates/doca` é o programa que junta tudo; é de quem coordena.

## Máquina
Windows 11 26300, um monitor de 1920x1080 a 144 Hz com escala de 125%, Rust gnullvm sem SDK da Microsoft,
crate `windows` 0.62.2 (fonte em `~/.cargo/registry/src/*/windows-0.62.2`).

## Relatório final, no máximo 20 linhas
O que funciona e como foi verificado (comando e resultado), o que não foi testado, limites e riscos,
e o que você precisaria mudar no contrato.
