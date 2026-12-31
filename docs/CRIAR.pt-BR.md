# Criar temas e widgets

[English](CRIAR.md) · **Português**

Um item da loja é só dados: um arquivo JSON e, nos temas, imagens. Não existe código dentro dele, e o que não está nesta página um item não consegue pedir.

## O caminho mais curto

- **Tema:** deixe a Doca do jeito que você gosta, abra **Loja → Criar → Salvar meu visual como tema…** e dê um nome. Seu papel de parede não vai junto.
- **Widget:** abra **Loja → Criar → Novo widget**. A Doca cria um rascunho em Documentos, abre no Bloco de Notas e mostra o widget na tela. Cada vez que você salva o arquivo, ele muda. Se algo estiver errado, a loja diz o quê.

Os dois viram um arquivo `.doca`, que qualquer pessoa com a Doca abre com dois cliques. Para aparecer na loja, veja [Enviar](#enviar).

## O arquivo

Na pasta de um item, o `item.json` tem duas partes: `item`, igual para todos, e `conteudo`, com um `tema` ou um `widget`.

| Campo de `item` | O que é |
|---|---|
| `id` | De 3 a 40 letras minúsculas sem acento, números ou `-`. É o nome da pasta e não muda mais |
| `versao` | Começa em 1 e sobe a cada mudança |
| `nome`, `autor` | Até 40 letras |
| `descricao` | Uma frase, até 140 letras |
| `licenca` | `CC0-1.0`, `CC-BY-4.0` ou `MIT` |
| `doca_minima` | A Doca mais antiga que entende o item: `0.15.0` |

Um campo com nome errado é recusado, e não ignorado.

## Tema

```json
{
  "item": {
    "id": "fim-de-tarde",
    "versao": 1,
    "nome": "Fim de tarde",
    "autor": "Seu nome",
    "descricao": "Madeira escura e luz baixa",
    "licenca": "CC0-1.0",
    "doca_minima": "0.15.0"
  },
  "conteudo": {
    "tema": {
      "claro_escuro": "Escuro",
      "vidro": "Fosco",
      "cantos": "Normais",
      "zoom": "Onda",
      "lupa": 60,
      "destaque": "#e0a458",
      "tinta": ["#1b1410", "#2a1a12"],
      "forca_da_tinta": 45,
      "fonte": "serifa",
      "textura": "lisa",
      "papel": "papel.jpg",
      "icones": { "explorer.exe": "pasta.png" }
    }
  }
}
```

| Campo | Valores |
|---|---|
| `claro_escuro` | `Automatico`, `Claro`, `Escuro` |
| `vidro` | `Transparente`, `Normal`, `Fosco` |
| `cantos` | `Retos`, `Normais`, `Redondos` |
| `zoom` | `Onda` (os vizinhos crescem junto) ou `Icone` (só o que está sob o mouse) |
| `lupa` | De 0 a 90, em porcentagem |
| `destaque` | A cor dos botões e do que está ligado, `#rrggbb` |
| `tinta` | Nenhuma, uma ou duas cores que tingem o vidro |
| `forca_da_tinta` | De 0 a 60, em porcentagem |
| `fonte` | `padrao`, `mono`, `serifa`, `tecnica`, `terminal` |
| `textura` | `lisa` ou `pontos` |
| `papel` | O nome da imagem do papel de parede. Pode faltar |
| `icones` | Do programa para uma imagem. O programa é o nome do arquivo (`explorer.exe`) ou o id de um app da Microsoft Store, em letras minúsculas |

Não há cor de texto: a Doca escolhe a que dá para ler sobre as suas cores. O tema de contraste do Windows sempre vence.

**Imagens:** PNG ou JPEG, com nome em minúsculas, sem acento nem espaço. Papel de parede até 3840×2160; ícones até 512×512, de preferência com fundo transparente. Até 64 ícones, para até 200 programas, e o item inteiro até 8 MB. Uma imagem que ninguém usa é recusada.

## Widget

```json
{
  "item": {
    "id": "meu-painel",
    "versao": 1,
    "nome": "Meu painel",
    "autor": "Seu nome",
    "descricao": "A hora e a carga do computador",
    "licenca": "CC0-1.0",
    "doca_minima": "0.15.0"
  },
  "conteudo": {
    "widget": {
      "opcoes": [{ "id": "memoria", "nome": "Mostrar a memória", "ligada": true }],
      "compacta": {
        "tamanho": "F",
        "raiz": { "tipo": "texto", "valor": "{hora}", "corpo": 40, "forte": true }
      },
      "completa": {
        "tamanho": "M",
        "raiz": {
          "tipo": "coluna",
          "vao": 6,
          "itens": [
            { "tipo": "texto", "valor": "{hora}", "corpo": 48, "forte": true },
            { "tipo": "texto", "valor": "{data}", "cor": "suave" },
            { "tipo": "espaco" },
            {
              "tipo": "linha",
              "vao": 8,
              "itens": [
                { "tipo": "icone", "nome": "processador", "cor": "destaque" },
                { "tipo": "barra", "dado": "processador" }
              ]
            },
            { "tipo": "se", "opcao": "memoria", "itens": [{ "tipo": "barra", "dado": "memoria" }] }
          ]
        }
      }
    }
  }
}
```

Todo widget tem duas formas, `compacta` e `completa`, e a pessoa escolhe. Cada uma tem um `tamanho` e uma `raiz`, a peça que contém as outras.

| `tamanho` | Largura × altura |
|---|---|
| `F` | 150 × 67 |
| `L` | 316 × 67 |
| `P` | 150 × 150 |
| `M` | 316 × 150 |
| `G` | 316 × 316 |

O widget também pode ficar em pé. Sozinha, a Doca troca linhas por colunas; se o resultado não agradar, descreva essa forma em `em_pe`, do lado de `raiz`.

### Peças

| `tipo` | Campos | O que faz |
|---|---|---|
| `coluna`, `linha` | `itens`, `vao` | Uma peça depois da outra, com `vao` pixels entre elas |
| `pilha` | `itens` | Uma peça sobre a outra |
| `espaco` | | Ocupa o que sobrar |
| `texto` | `valor`, `corpo` (8 a 100), `forte`, `cor` | Uma linha de texto, com dados entre chaves: `"{hora} · {dia}"` |
| `icone` | `nome`, `corpo`, `cor` | `relogio`, `calendario`, `musica`, `bateria`, `processador`, `memoria`, `nota` |
| `barra`, `anel` | `dado` | Um nível: `bateria`, `processador`, `memoria`, `musica.posicao` |
| `grafico` | `dados` | O último minuto de um a três níveis |
| `mes` | `segunda` | O calendário do mês; `segunda` faz a semana começar na segunda-feira |
| `capa` | | A capa do que está tocando |
| `botao` | `acao` | `musica.tocar`, `musica.voltar`, `musica.avancar` |
| `aparelhos` | | A bateria dos aparelhos Bluetooth |
| `notas` | | Um papel para escrever |
| `se` | `opcao`, `itens`, `senao` | Mostra `itens` com a opção ligada e `senao` com ela desligada |

`cor` é `texto`, `suave` ou `destaque`. As cores vêm do tema de quem usa. Até 64 peças, em até 8 níveis.

### Dados

| Entre chaves | Exemplo |
|---|---|
| `hora` | 14:32 |
| `data` | quinta-feira, 31 de dezembro |
| `dia`, `semana`, `mes` | 31, quinta-feira, dezembro |
| `bateria`, `carregando` | A carga e se está na tomada |
| `processador`, `memoria` | 12%, 46% |
| `musica.titulo`, `musica.artista`, `musica.posicao` | O que está tocando |

Janelas, notificações, área de transferência e arquivos ficam de fora de propósito.

### Opções

Até quatro em `opcoes`, cada uma com `id`, `nome` e `ligada`. Aparecem no menu do widget. Use com a peça `se`.

## Enviar

1. Junte `item.json` e as imagens numa pasta com o nome do `id`. O README do repositório da loja mostra como tirar essa pasta de um `.doca`.
2. Abra um pull request no repositório da loja com a pasta dentro de `itens/`.
3. A conferência automática diz se falta algo. Uma pessoa olha o item antes de ele entrar.

Só envie o que é seu ou o que a licença deixa redistribuir. Nada de logotipo de outra empresa nos ícones.
