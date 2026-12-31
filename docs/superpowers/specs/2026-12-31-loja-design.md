# Doca 0.15: Loja de temas e widgets

Situação: desenho aprovado em 2026-12-31; maquete em avaliação. "Decisão minha" marca o que o dono do projeto ainda não disse com as próprias palavras.

## Para quê

Deixar o PC com a cara da pessoa em poucos cliques, e permitir que outras pessoas criem temas e widgets. A loja deve ser pequena, simples, ágil, leve e bonita, como o resto da Doca.

**Dá certo se:** alguém abre a loja, testa um tema e fica com ele sem ler instruções; e alguém de fora consegue enviar um item sem falar com o autor.

**Dá errado se:** a Doca parada ficar pesada, um item conseguir rodar código ou ler dados da pessoa, um tema deixar texto ilegível, ou o papel de parede antigo se perder.

## O que entra

1. Loja com três abas: Temas, Widgets e Instalados.
2. Temas que mudam cores, vidro, cantos, zoom, ícones e papel de parede.
3. Seis widgets na área de trabalho: relógio, calendário, música, bateria, uso do PC e notas.
4. Criar: salvar o visual atual como tema, exportar para arquivo e escrever um widget vendo o resultado na hora.
5. Enviar: pedido no GitHub, conferência automática e aprovação do dono do projeto.

## O que não entra

- Clima, cotações ou qualquer widget que use a internet.
- Editor visual de widgets (decisão minha: na 0.15 o widget é um arquivo de texto; o editor vem se houver procura).
- Contas, notas, comentários, contagem de downloads, pagamento e atualização automática de itens.
- Código, script, página web, fonte ou comando dentro de um item.

## Caminhos considerados

| Caminho | A favor | Contra |
|---|---|---|
| **Itens só com dados, desenhados pela Doca** (escolhido) | Seguro, leve, sempre com a cara da Doca | O criador só usa as peças que existem |
| Widgets em HTML (WebView2) | Liberdade total | Dezenas de MB por widget, e código de estranhos num programa que vê janelas e avisos |
| Widgets em WebAssembly | Isolado e flexível | Motor novo e difícil de criar para quem não programa |

O catálogo fica num repositório do GitHub, com arquivos assinados. Servidor próprio custaria dinheiro e quebraria a promessa de só falar com o GitHub.

## A tela

Mesma linguagem das Configurações: vidro, abas à esquerda, uma cor de destaque, a fonte e os botões de sempre. Modo de uso, não vitrine: sem banner, carrossel ou selo.

```
┌───────────────┬──────────────────────────────────────┐
│ Loja          │ 🔍 Buscar                         ✕  │
│               │ ┌───────────┐ ┌───────────┐ ┌──────  │
│ ▌Temas        │ │ ░░░░░░░░░ │ │ ▒▒▒▒▒▒▒▒▒ │ │        │
│  Widgets      │ │  ▢▢▢▢ ▭  │ │  ▢▢▢▢ ▭  │ │        │
│  Instalados ① │ │ Aurora    │ │ Papel     │ │        │
│               │ │ caio      │ │ caio      │ │        │
│               │ │  [Testar] │ │  [Em uso] │ │        │
│ + Criar       │ └───────────┘ └───────────┘ └──────  │
└───────────────┴──────────────────────────────────────┘
Testando:   [ Aurora   Voltar  |  Manter ]
```

- **Entrar:** botão direito na dock → **Loja…**; "Mais temas" em Configurações → Aparência; ou "loja" no launchpad.
- **Prévia do tema:** miniatura do papel de parede (160×90, JPEG de até 6 KB, dentro do catálogo assinado) com uma dock pequena desenhada nas cores do item. Um texto discreto diz "Ícones" ou "Papel de parede" quando o tema os muda.
- **Prévia do widget:** o próprio widget, com dados de exemplo.
- **Testar:** muda tudo na hora. **Manter** guarda; **Voltar**, Esc ou fechar a loja desfazem.
- **Widget:** **Adicionar** põe na área de trabalho, no primeiro espaço livre. Lá, arrasta-se para mover; o botão direito abre as opções.
- **Instalados:** itens da pessoa, com Atualizar, Exportar e Remover.
- **Criar:** Salvar meu visual como tema · Novo widget · Abrir arquivo… · Enviar para a loja.

**Estados:** carregando mostra cartões vazios; sem internet mostra o último catálogo guardado e um aviso com **Tentar de novo**; busca vazia sugere limpar; item que pede versão mais nova mostra "Precisa da Doca X"; item retirado continua funcionando e mostra "Retirado da loja".

**Movimento:** 150 a 250 ms, entrada que desacelera, sempre interrompível, e nada quando o Windows pede menos animação. Os cartões não entram em fila.

**Acessos:** tudo por teclado, leitor de tela, toque, tema de contraste e nas oito línguas. Nome e descrição do item ficam na língua do autor.

## O item

Um arquivo `.doca`, igual na loja e entre amigos:

```
DOCA1 <tamanho do cabeçalho>\n
{cabeçalho JSON: item e lista de imagens com tamanho}
<imagens, uma após a outra>
```

Limites: arquivo de 8 MB; cabeçalho de 64 KB; até 65 imagens; PNG ou JPEG; ícone de até 512 px de lado; papel de parede de até 3840×2160. Campo desconhecido é recusado. Identificador só com `a-z`, `0-9` e `-`, de 3 a 40 letras.

Todo item tem: `id`, `versao`, `nome` (até 40), `autor` (até 40), `descricao` (até 140), `licenca` (`CC0-1.0`, `CC-BY-4.0` ou `MIT`) e `doca_minima`.

**Tema:** `claro_escuro`, `vidro`, `cantos`, `zoom`, `lupa`, `destaque`, `tinta` (até duas cores), `forca_da_tinta` (0 a 60), `fonte` e `textura`, mais `papel` e `icones` opcionais. O tema não escolhe a cor do texto: a Doca a calcula, então nenhum tema fica ilegível. O contraste do Windows manda em tudo.

**Fonte:** escolhida de uma lista fechada. Do Windows 11, sem baixar nada: `padrao` (Segoe UI Variable), `mono` (Cascadia Mono a 92% nos textos, Bahnschrift Condensed nos números grandes), `serifa` (Sitka) e `tecnica` (Bahnschrift). Para baixar, só quando o tema depende dela: `terminal` (VT323, 149 KB, licença OFL 1.1, com os acentos do português e do alemão conferidos). A fonte baixada vem do catálogo assinado, nunca de dentro de um item; é carregada só pela Doca, sem instalar no Windows; e é apagada quando nenhum tema instalado a usa. Se faltar, vale a padrão. Japonês, chinês e coreano continuam na fonte do Windows para essas línguas.

**Textura:** `lisa` ou `pontos`. Com `pontos`, barras, anel, relógio e capa da música nos widgets ganham meio-tom na cor de destaque, e o dia de hoje fica quadrado. É pintada só quando o dado muda; com o ponteiro em cima, a capa volta às cores originais. No contraste do Windows, sempre `lisa`.

**Ícones:** trocados pelo nome do executável, ou pelo identificador nos programas da Microsoft Store. Só arte própria ou de licença livre; logotipos de terceiros são recusados na revisão.

**Widget:** duas formas obrigatórias, `compacta` e `completa`. Cada uma tem um `tamanho` (F 150×67, L 316×67, P 150×150, M 316×150, G 316×316) e uma árvore de até 64 peças e 8 níveis:

- Arrumação: `coluna`, `linha`, `pilha`, `espaco`
- Conteúdo: `texto`, `icone`, `capa`, `barra`, `anel`, `grafico`, `mes`, `notas`
- Ação: `botao`, só com `musica.tocar`, `musica.voltar` e `musica.avancar`

Dados que uma peça pode mostrar: `hora`, `data`, `dia`, `semana`, `bateria`, `carregando`, `processador`, `memoria`, `musica.titulo`, `musica.artista` e `musica.posicao`. Janelas, avisos, área de transferência e arquivos não estão na lista e não podem ser pedidos.

As cores são as da paleta (`texto`, `suave`, `destaque`), para combinar com qualquer tema. As notas ficam só no PC, fora dos itens e da exportação.

## Blocos: posição, direção e camada

Aprovado pelo dono em 2026-12-31, na maquete.

A dock, a barra e cada widget são **blocos** com as mesmas regras. É a junção de hoje entre a dock e a barra, aberta para qualquer bloco.

- **Posição:** cada bloco vai para onde for arrastado, em qualquer monitor. Perto da borda ou do meio da tela ele gruda no lugar certo.
- **Direção:** horizontal ou vertical, por bloco. De pé, o widget troca largura por altura e as linhas viram colunas. Calendário e nota compacta são quadrados e não têm essa opção.
- **Encaixe:** soltar um bloco a menos de 30 px de outro o prende em cima, embaixo ou dos lados, alinhado à ponta, ao meio ou onde foi solto. O contorno mostra antes onde ele vai ficar. Presos, viram um vidro só, com um traço entre as partes. A meia largura passa de 150 para 158 e a dock e a barra para 67, e assim tudo fecha sem degraus.
- **Quem manda no grupo:** a dock; sem ela, a barra; sem as duas, o primeiro bloco. Arrastar quem manda leva o grupo. Arrastar outro bloco tira só ele, e os que estavam presos nele procuram outro vizinho. Virar quem manda vira o grupo.
- **Camada:** acima de tudo ou abaixo de tudo. A dock e a barra começam acima; os widgets, abaixo. O grupo usa a de quem manda; ao sair, o bloco volta à sua. Acima de tudo ainda some em jogo de tela cheia.
- **Limites:** nada fica por cima de outro bloco nem fora da tela. Encaixe que não cabe não é oferecido, e a direção que não cabe fica apagada, com o motivo.
- **Opção própria:** cada widget pode ter até quatro opções de ligar e desligar, declaradas no item (`opcoes`), e a peça `se` mostra um conteúdo ou outro conforme a opção. Continua sendo só dado. Na estreia: data no relógio, semana começando na segunda, capa da música, aparelhos da bateria e gráfico do uso.
- **Teclado:** "Mover" no menu, setas para andar, Enter para soltar, Esc para desistir.

Por dentro: as regras ficam em `types/src/block.rs`. Cada grupo de widgets é uma janela só, com o vidro recortado pelo contorno; preso à dock, o widget é uma janela encostada nela. A posição é guardada a partir do ponto mais próximo da tela (início, meio ou fim), e por isso vale em outra resolução. A configuração antiga é convertida na primeira abertura e tudo fica no mesmo lugar.

## O widget na tela

| Widget | Compacto | Completo | O que sai da Doca |
|---|---|---|---|
| Relógio | F: hora | M: hora e data | Hora da barra |
| Calendário | P: dia de hoje | G: mês | Calendário do painel |
| Música | L: capa, pausar e avançar | M: capa, três botões e andamento | Música da barra e do painel |
| Bateria | F: carga do PC | M: PC e aparelhos Bluetooth | Bateria da barra |
| Uso do PC | F: CPU e RAM | M: com gráfico | Medidor da barra |
| Notas | P | M | Nada |

O botão direito num widget oferece forma, direção, camada, **Reservar espaço na tela**, **Tirar da Doca**, a opção própria do widget, **Soltar do grupo** e **Remover**. Na dock e na barra aparecem as que fazem sentido.

- **Tirar da Doca:** enquanto o widget está na tela, a função repetida some da Doca e volta sozinha quando ele sai, inclusive se o monitor for desligado. Vem ligado em calendário, música e uso do PC. Em relógio e bateria vem desligado (decisão minha): uma janela maximizada cobre o widget, e a pessoa ficaria sem hora e sem aviso de carga. Se o widget reservar espaço, passa a vir ligado neles também. Bateria abaixo de 20% sempre aparece na barra.
- **Reservar espaço:** vale para o grupo e não depende da camada. Desligado, as janelas ocupam a tela toda. Ligado, as janelas maximizadas param antes dele. O Windows só reserva faixas inteiras a partir de uma borda, então os widgets do mesmo lado dividem uma faixa, e o lado é o mais perto do widget. A reserva é desfeita ao desligar, remover ou fechar a Doca, e em jogo de tela cheia não vale. No máximo 40% da largura do monitor; acima disso a opção fica apagada, com o motivo.

## Segurança

- O catálogo vem do repositório `caionunespn/doca-loja`, em releases, e é assinado com uma chave **nova**, separada da chave das atualizações e fora do GitHub.
- Cada item do catálogo traz tamanho e SHA-256. Se não bater, nada é instalado.
- O catálogo tem um número que só cresce; um menor que o último visto é recusado.
- Um arquivo recebido de um amigo não tem assinatura, mas passa pelas mesmas regras e só contém dados.
- A Doca só consulta a loja quando a pessoa a abre. O README passa a dizer isso.

## O papel de parede

Antes de trocar, a Doca anota no disco o papel de cada monitor. **Voltar** ou remover o tema devolve. Se a Doca fechar durante um teste, a próxima abertura devolve antes de tudo. Com apresentação de slides ou Destaques do Windows, que não dão para devolver com certeza, o tema muda o resto e deixa o papel como está, com um aviso.

## Leveza (metas, medidas antes de lançar)

- Sem cache pesado. No disco ficam só os itens que a pessoa instalou e um arquivo do catálogo, de até 1 MB, trocado a cada visita. Voltar de um teste ou remover um item apaga o arquivo dele.
- Na memória, só os ícones e o visual do tema em uso. Ao fechar a loja, miniaturas e prévias são soltas.

- Loja fechada: nenhuma thread, janela ou conexão.
- Com relógio, música e uso do PC na tela: até 0,1% de um núcleo e 12 MB além do que a Doca usa hoje.
- Loja pronta em até 100 ms com o catálogo guardado.
- Widget só repinta quando o dado muda. Para com jogo em tela cheia, sessão bloqueada ou tela desligada.
- Instalador cresce no máximo 1 MB.

## Envio

1. A pessoa escolhe **Enviar para a loja**. A Doca exporta o arquivo e abre a página de instruções no GitHub.
2. Ela abre um pedido com o arquivo. É preciso ter conta no GitHub.
3. Uma checagem automática, sem acesso a segredos, confere formato, limites, licença e nome repetido.
4. O dono abre o arquivo na Doca, olha e aprova.
5. `publicar.sh`, no PC do dono, assina e publica o catálogo.

Para retirar um item, basta tirá-lo do catálogo e publicar de novo.

## Lançamento

Doze temas, todos com papel de parede próprio:

| Grupo | Temas |
|---|---|
| Dev, com as cores do projeto original | Catppuccin, Tokyo Night, Dracula, Gruvbox, Kanagawa, Nord |
| Nerd, arte nossa | Sangue (Blood), Fósforo (monitor antigo), Portátil (videogame de bolso), Planta (desenho técnico), Neon (anos 80) |
| Neutro | Papel |

Sangue, Fósforo, Portátil, Planta, Neon e Papel também trocam os ícones dos programas do Windows. Fósforo e Portátil usam a fonte `terminal`. Sangue, Fósforo e Portátil usam a textura `pontos`.

Os temas dev usam só as cores, com crédito e licença na descrição. Antes de publicar, conferir em cada projeto a licença e a regra de uso do nome. LCARS, Matrix, Evangelion e Windows 98 ficam de fora pelo risco de marca.

Seis widgets vêm no programa, e a loja abre com pelo menos seis estilos a mais. O repositório da loja é publicado antes da 0.15.

**Sangue** é o primeiro, a pedido do dono: inspirado na linguagem Blood (blood-lang.org). Fundo `#0c0c0c`, destaque `#dc1f3a`, vidro fosco, cantos retos, fonte `mono`, textura `pontos`, papel de parede e ícones em meio-tom pontilhado. Papel usa a fonte `serifa`; Neon, a `tecnica`; os outros, a padrão. A arte é nossa: sem o logo, a gota ou o nome Blood no título; a descrição diz "Inspirado na linguagem Blood". Seis widgets vêm no programa, e a loja abre com pelo menos seis estilos a mais. O repositório da loja é publicado antes da 0.15.

## Maior risco

Manter janelas atrás das outras e visíveis em **Mostrar área de trabalho**, sem injetar nada no Explorer. O plano começa provando isso. Se não der, os widgets somem com Win+D e voltam depois, e o dono decide se aceita.

## De onde vieram as ideias

- Impeccable: estados completos, familiaridade e movimento só com função.
- OpenUI (thesysdev): conjunto fechado de peças descritas como dados.
- Skills do Emil Kowalski: entrada que desacelera e animação interrompível.
- Raycast Store: envio por pedido no GitHub, com revisão.
- UI UX Pro Max: só como lista de conferência; não cobre Rust e é voltada sobretudo à web.
