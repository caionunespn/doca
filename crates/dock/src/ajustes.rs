//! A janela de configurações: cada mudança vale na hora, para ver a dock mudar ao lado.
use crate::cena::{tom, Ambiente};
use crate::conta;
use crate::lado;
use crate::menu;
use crate::trocador::acha;
use crate::Dpi;
use doca_idioma::{t, tf};
use doca_tipos::{AcaoDock, Atualizacao, Cantos, Cor, Edicao, Juncao, Lado, Opcoes, Pagina, Recolher, Tema, Vidro, Zoom, TAMANHOS};
use smooth_compose::glass::{fade, go, scale};
use smooth_compose::parts::Caret;
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Painter, Shape, TextStyle};
use smooth_motion::Motion;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::{Vector2, Vector3};

const LARGURA: f32 = 640.0;
const ALTURA: f32 = 408.0;
const MARGEM: f32 = 36.0;
const M: f32 = 18.0;
/// A coluna dos grupos.
const LATERAL: f32 = 176.0;
const X: Rect = rect(LARGURA - 46.0, 14.0, 32.0, 32.0);
const BUSCA: Rect = rect(LATERAL + M, 14.0, LARGURA - LATERAL - 2.0 * M - 40.0, 34.0);
/// Onde fica o texto da busca.
const CAMPO: Rect = rect(BUSCA.x + 32.0, BUSCA.y, BUSCA.w - 42.0, BUSCA.h);
const TOPO: f32 = 62.0;
const LINHA: f32 = 46.0;
/// Quantas linhas aparecem de uma vez.
const CABEM: usize = ((ALTURA - TOPO - 14.0) / LINHA) as usize;
/// Letras na busca.
const MAXIMO: usize = 40;
const JA: Duration = Duration::ZERO;

enum Tipo {
    /// Um nome vazio é um ponto no meio do caminho.
    Escolha(&'static [&'static str]),
    Cores,
    /// O menor, o maior, o passo e o valor de agora, em por cento.
    Desliza(u8, u8, u8, fn(&Opcoes) -> u8),
    Liga,
    /// Uma miniatura da tela com as barras, para arrastar.
    Mapa,
    /// Cinco desenhos: separadas, e o relógio de cada lado.
    Juntar,
    /// Um botão que volta tudo ao começo, com um segundo clique para confirmar.
    Restaura,
    /// Um botão com a língua de agora, que abre o menu das outras.
    Lingua,
    /// O nome, a versão, quem fez e a licença, só para ler.
    Sobre,
    /// Como está a atualização, e o botão que procura ou instala.
    Atualiza,
    /// Um botão que abre a página no navegador, e o que ele diz.
    Abre(&'static str, Pagina),
}

/// Cada opção vira um número: a posição da escolha, o passo do deslizante, ou zero e um.
struct Linha {
    nome: &'static str,
    /// Outras palavras pelas quais a busca a acha.
    palavras: &'static str,
    tipo: Tipo,
    ler: fn(&Opcoes) -> usize,
    por: fn(&mut Opcoes, usize),
}

const TEMAS: [Tema; 3] = [Tema::Automatico, Tema::Claro, Tema::Escuro];
const VIDROS: [Vidro; 3] = [Vidro::Transparente, Vidro::Normal, Vidro::Fosco];
const CANTOS: [Cantos; 3] = [Cantos::Retos, Cantos::Normais, Cantos::Redondos];
const CORES: [(Cor, &str); 8] = [
    (Cor::Nenhuma, "Nenhuma"),
    (Cor::Capa, "Capa da música"),
    (Cor::Azul, "Azul"),
    (Cor::Roxo, "Roxo"),
    (Cor::Rosa, "Rosa"),
    (Cor::Vermelho, "Vermelho"),
    (Cor::Laranja, "Laranja"),
    (Cor::Verde, "Verde"),
];
const ZOOMS: [Zoom; 2] = [Zoom::Onda, Zoom::Icone];
const RECOLHER: [Recolher; 3] = [Recolher::Nunca, Recolher::Um, Recolher::Esconder];
const LUPA: u8 = 10;
const TAMANHO: u8 = 5;

/// O lugar da língua no menu.
fn da_lingua(o: &Opcoes) -> usize {
    doca_idioma::todos().iter().position(|l| l.0 == o.idioma).unwrap_or(0)
}
fn lugar<T: PartialEq>(v: &[T], x: &T) -> usize {
    v.iter().position(|y| y == x).unwrap_or(0)
}

/// Onde a barra está na tela: da esquerda para a direita e de cima para baixo, de 0 a 4.
fn ponto(o: &Opcoes, relogio: bool) -> (usize, usize) {
    let linha = usize::from(if relogio { o.relogio_linha } else { o.linha }.min(4));
    let longe = if matches!(o.lado, Lado::Cima | Lado::Esquerda) { linha } else { 4 - linha };
    let ao_longo = (coluna(o, relogio) + 2) as usize;
    if o.lado.em_pe() {
        (longe, ao_longo)
    } else {
        (ao_longo, longe)
    }
}
/// Leva a barra para lá. Mexer no relógio o separa dos ícones.
fn por_no_ponto(o: &mut Opcoes, relogio: bool, (x, y): (usize, usize)) {
    let (ao_longo, longe) = if o.lado.em_pe() { (y, x) } else { (x, y) };
    let coluna = ao_longo.min(4) as i8 - 2;
    let linha = if matches!(o.lado, Lado::Cima | Lado::Esquerda) { longe.min(4) } else { 4 - longe.min(4) } as u8;
    if relogio {
        (o.relogio_coluna, o.relogio_linha, o.juncao) = (coluna, linha, Juncao::Nenhuma);
    } else {
        (o.coluna, o.linha) = (coluna, linha);
        o.encostar();
    }
}
/// O ponto ao longo da borda, como a dock o usa de verdade.
fn coluna(o: &Opcoes, relogio: bool) -> i8 {
    let c = if relogio { conta::coluna_do_relogio(o.relogio_coluna, o.juncao == Juncao::Nenhuma && o.linha == o.relogio_linha) } else { o.coluna };
    c.clamp(-2, 2)
}
/// De que lado dos ícones se vê o relógio, na ordem Não, Acima, Abaixo, Esquerda e Direita.
const JUNCOES: [Juncao; 5] = [Juncao::Nenhuma, Juncao::Acima, Juncao::Abaixo, Juncao::Esquerda, Juncao::Direita];
fn juncao_na_tela(lado: Lado, j: Juncao) -> usize {
    let vista = match (lado, j) {
        (Lado::Embaixo, j) | (_, j @ Juncao::Nenhuma) => j,
        (Lado::Cima, Juncao::Acima) => Juncao::Abaixo,
        (Lado::Cima, Juncao::Abaixo) => Juncao::Acima,
        (Lado::Cima, j) => j,
        (_, Juncao::Esquerda) => Juncao::Acima,
        (_, Juncao::Direita) => Juncao::Abaixo,
        (Lado::Esquerda, Juncao::Acima) | (Lado::Direita, Juncao::Abaixo) => Juncao::Direita,
        _ => Juncao::Esquerda,
    };
    lugar(&JUNCOES, &vista)
}

fn juncao_da_tela(lado: Lado, vista: usize) -> Juncao {
    JUNCOES.into_iter().find(|j| juncao_na_tela(lado, *j) == vista).unwrap_or(Juncao::Nenhuma)
}

/// As duas barras numa miniatura da tela em `tela`. As proporções são de desenho; os pontos, os de verdade.
fn mini(o: &Opcoes, tela: Rect) -> [Rect; 2] {
    let (l, alta) = if o.lado.em_pe() { (tela.h, tela.w) } else { (tela.w, tela.h) };
    const BORDA: f32 = 5.0;
    const ICONES: f32 = 13.0;
    const RELOGIO: f32 = 9.0;
    let compacta = |relogio| o.modo(relogio) == Recolher::Um;
    let li = if compacta(false) { ICONES * 1.5 } else { l * 0.44 };
    let lr = if compacta(true) { l * 0.12 } else { l * 0.22 };
    let em = |c: i8, larga: f32, de: f32, ate: f32| conta::coluna(c, de + larga / 2.0, l / 2.0, ate - larga / 2.0) - larga / 2.0;
    let pe = |linha: u8, grossa: f32| alta - BORDA - (alta - 2.0 * BORDA - grossa) * f32::from(linha.min(4)) / 4.0;
    let (icones, relogio) = match o.juncao {
        Juncao::Nenhuma => {
            let juntas = o.linha == o.relogio_linha;
            let c = coluna(o, true);
            let x = em(c, lr, BORDA, l - BORDA);
            // Na mesma linha, os ícones desviam.
            let (de, ate) = if !juntas {
                (BORDA, l - BORDA)
            } else if c < 0 {
                (x + lr + BORDA, l - BORDA)
            } else {
                (BORDA, x - BORDA)
            };
            let i = rect(em(coluna(o, false), li, de, ate), pe(o.linha, ICONES) - ICONES, li, ICONES);
            let y = if juntas { i.bottom() } else { pe(o.relogio_linha, RELOGIO) };
            let eixo = if o.lado.em_pe() && (juntas || o.relogio_linha == 0) { (ICONES - RELOGIO) / 2.0 } else { 0.0 };
            (i, rect(x, y - RELOGIO - eixo, lr, RELOGIO))
        }
        Juncao::Esquerda | Juncao::Direita => {
            let x = em(coluna(o, false), li + lr, BORDA, l - BORDA);
            let y = pe(o.linha, ICONES) - ICONES;
            let esquerda = o.juncao == Juncao::Esquerda;
            (rect(if esquerda { x + lr } else { x }, y, li, ICONES), rect(if esquerda { x } else { x + li }, y + (ICONES - RELOGIO) / 2.0, lr, RELOGIO))
        }
        j => {
            let larga = li.max(lr);
            let x = em(coluna(o, false), larga, BORDA, l - BORDA) + (larga - li) / 2.0;
            let y = pe(o.linha, ICONES + RELOGIO) - ICONES - RELOGIO;
            let acima = j == Juncao::Acima;
            (rect(x, if acima { y + RELOGIO } else { y }, li, ICONES), rect(x + (li - lr) / 2.0, if acima { y } else { y + ICONES }, lr, RELOGIO))
        }
    };
    [icones, relogio].map(|r| lado::para_tela(o.lado, alta, r).offset(tela.x, tela.y))
}
/// As opções com a barra solta com o meio em `p` da miniatura: no ponto mais perto, ou grudada na outra.
fn solta_na_mini(o: &Opcoes, tela: Rect, relogio: bool, p: (f32, f32)) -> Opcoes {
    let longe = |r: Rect| (r.cx() - p.0).hypot(r.cy() - p.1);
    let perto = |relogio: bool| {
        let todos = (0..25).map(|i| {
            let mut n = *o;
            por_no_ponto(&mut n, relogio, (i % 5, i / 5));
            n
        });
        todos.min_by(|a, b| longe(mini(a, tela)[relogio as usize]).total_cmp(&longe(mini(b, tela)[relogio as usize]))).unwrap_or(*o)
    };
    let barras = mini(o, tela);
    let mao = Rect { x: p.0 - barras[relogio as usize].w / 2.0, y: p.1 - barras[relogio as usize].h / 2.0, ..barras[relogio as usize] };
    let (icones, r) = if relogio { (barras[0], mao) } else { (mao, barras[1]) };
    let gruda = if relogio || o.juncao == Juncao::Nenhuma { conta::lado(icones, r, 4.0, None) } else { None };
    let mut n = if relogio && gruda.is_some() { *o } else { perto(relogio) };
    if let Some(j) = gruda {
        n.juncao = juncao_da_tela(n.lado, lugar(&JUNCOES, &j));
    }
    n
}

/// O nome, o ícone e as linhas de cada grupo.
const GRUPOS: [(&str, char, &[Linha]); 5] = [
    (
        "Aparência",
        '\u{E790}',
        &[
            Linha {
                nome: "Tema",
                palavras: "modo noturno",
                tipo: Tipo::Escolha(&["Automático", "Claro", "Escuro"]),
                ler: |o| lugar(&TEMAS, &o.aparencia.tema),
                por: |o, i| o.aparencia.tema = TEMAS[i],
            },
            Linha {
                nome: "Vidro",
                palavras: "transparência opacidade",
                tipo: Tipo::Escolha(&["Transparente", "Normal", "Fosco"]),
                ler: |o| lugar(&VIDROS, &o.aparencia.vidro),
                por: |o, i| o.aparencia.vidro = VIDROS[i],
            },
            Linha {
                nome: "Cor",
                palavras: "tinta capa da música azul roxo rosa vermelho laranja verde",
                tipo: Tipo::Cores,
                ler: |o| lugar(&CORES.map(|c| c.0), &o.aparencia.cor),
                por: |o, i| o.aparencia.cor = CORES[i].0,
            },
            Linha {
                nome: "Cantos",
                palavras: "bordas arredondadas",
                tipo: Tipo::Escolha(&["Retos", "Normais", "Redondos"]),
                ler: |o| lugar(&CANTOS, &o.aparencia.cantos),
                por: |o, i| o.aparencia.cantos = CANTOS[i],
            },
            Linha {
                nome: "Tamanho",
                palavras: "escala maior menor",
                tipo: Tipo::Desliza(*TAMANHOS.start(), *TAMANHOS.end(), TAMANHO, |o| o.tamanho),
                ler: |o| usize::from(o.tamanho.saturating_sub(*TAMANHOS.start()) / TAMANHO),
                por: |o, i| o.tamanho = TAMANHOS.start() + i as u8 * TAMANHO,
            },
            Linha {
                nome: "Zoom ao passar o mouse",
                palavras: "lupa onda wave hover crescer",
                tipo: Tipo::Escolha(&["Em onda", "Só o ícone"]),
                ler: |o| lugar(&ZOOMS, &o.aparencia.zoom),
                por: |o, i| o.aparencia.zoom = ZOOMS[i],
            },
            Linha {
                nome: "Tamanho do zoom",
                palavras: "lupa aumentar ícone ampliar",
                tipo: Tipo::Desliza(0, 90, LUPA, |o| o.aparencia.lupa),
                ler: |o| usize::from(o.aparencia.lupa / LUPA),
                por: |o, i| o.aparencia.lupa = i as u8 * LUPA,
            },
        ],
    ),
    (
        "Posição",
        '\u{E7C2}',
        &[
            Linha { nome: "Orientação", palavras: "deitada em pé lado posição", tipo: Tipo::Escolha(&["Horizontal", "Vertical"]), ler: |o| o.lado.em_pe().into(), por: |o, i| o.orientar(i == 1) },
            Linha {
                nome: "Posição das barras",
                palavras: "lugar mover relógio ícones esquerda direita centro meio alto topo embaixo horizontal vertical tela",
                tipo: Tipo::Mapa,
                ler: |_| 0,
                por: |_, _| {},
            },
            Linha {
                nome: "Juntar o relógio",
                palavras: "acoplar grudar unir separar barras acima abaixo esquerda direita",
                tipo: Tipo::Juntar,
                ler: |o| juncao_na_tela(o.lado, o.juncao),
                por: |o, i| o.juncao = juncao_da_tela(o.lado, i),
            },
        ],
    ),
    (
        "Comportamento",
        '\u{E7C4}',
        &[
            Linha {
                nome: "Barra dos ícones",
                palavras: "recolher esconder sozinha ocultar",
                tipo: Tipo::Escolha(&["À vista", "Um ícone", "Esconder"]),
                ler: |o| lugar(&RECOLHER, &o.icones),
                por: |o, i| o.icones = RECOLHER[i],
            },
            Linha {
                nome: "Barra do relógio",
                palavras: "recolher esconder sozinha ocultar",
                tipo: Tipo::Escolha(&["À vista", "Só a hora", "Esconder"]),
                ler: |o| lugar(&RECOLHER, &o.relogio),
                por: |o, i| o.relogio = RECOLHER[i],
            },
            Linha { nome: "No lugar da barra do Windows", palavras: "tarefas substituir", tipo: Tipo::Liga, ler: |o| o.no_lugar_da_barra.into(), por: |o, i| o.no_lugar_da_barra = i > 0 },
            Linha {
                nome: "Janela maximizada",
                palavras: "maximizar tela cheia full screen reservar espaço por baixo acima",
                tipo: Tipo::Escolha(&["Tela toda", "Até a dock"]),
                ler: |o| (!o.janelas_por_baixo).into(),
                por: |o, i| o.janelas_por_baixo = i == 0,
            },
        ],
    ),
    (
        "Atalhos e sistema",
        '\u{E765}',
        &[
            Linha {
                nome: "Idioma",
                // Em todas, para quem caiu numa que não lê.
                palavras: "língua tradução language idioma langue sprache 言語 语言 언어",
                tipo: Tipo::Lingua,
                ler: da_lingua,
                por: |o, i| o.idioma = doca_idioma::todos()[i].0,
            },
            Linha { nome: "Tecla Windows abre os aplicativos", palavras: "atalho launchpad iniciar teclado", tipo: Tipo::Liga, ler: |o| o.tecla_windows.into(), por: |o, i| o.tecla_windows = i > 0 },
            Linha { nome: "Alt+Tab da Doca", palavras: "atalho trocar janelas teclado", tipo: Tipo::Liga, ler: |o| o.alt_tab.into(), por: |o, i| o.alt_tab = i > 0 },
            Linha { nome: "Iniciar com o Windows", palavras: "ligar abrir junto", tipo: Tipo::Liga, ler: |o| o.iniciar_com_windows.into(), por: |o, i| o.iniciar_com_windows = i > 0 },
            Linha {
                nome: "Guardar o que copio", palavras: "copiados área de transferência histórico", tipo: Tipo::Liga, ler: |o| o.guardar_copiados.into(), por: |o, i| o.guardar_copiados = i > 0
            },
            Linha {
                nome: "Mostrar a captura de tela na dock",
                palavras: "print printscreen recorte miniatura imagem copiar texto ocr",
                tipo: Tipo::Liga,
                ler: |o| o.mostrar_captura.into(),
                por: |o, i| o.mostrar_captura = i > 0,
            },
            Linha { nome: "Configurações iniciais", palavras: "restaurar reset resetar padrão voltar redefinir", tipo: Tipo::Restaura, ler: |_| 0, por: |o, _| *o = Opcoes::default() },
        ],
    ),
    (
        "Sobre",
        '\u{E946}',
        &[
            Linha { nome: "Doca", palavras: "versão criador autor quem fez caio nunes licença mit", tipo: Tipo::Sobre, ler: |_| 0, por: |_, _| {} },
            Linha { nome: "Atualização", palavras: "versão nova procurar atualizar update instalar", tipo: Tipo::Atualiza, ler: |_| 0, por: |_, _| {} },
            Linha {
                nome: "Procurar todo dia",
                palavras: "atualização automática sozinha versão nova internet github",
                tipo: Tipo::Liga,
                ler: |o| o.procurar_atualizacao.into(),
                por: |o, i| o.procurar_atualizacao = i > 0,
            },
            Linha { nome: "O que mudou nesta versão", palavras: "novidades notas changelog", tipo: Tipo::Abre("Novidades", Pagina::Novidades), ler: |_| 0, por: |_, _| {} },
            Linha { nome: "Licença MIT", palavras: "termos direitos uso", tipo: Tipo::Abre("Ler a licença", Pagina::Licenca), ler: |_| 0, por: |_, _| {} },
            Linha { nome: "Código aberto", palavras: "github fonte projeto repositório", tipo: Tipo::Abre("Ver no GitHub", Pagina::Projeto), ler: |_| 0, por: |_, _| {} },
        ],
    ),
];
const SOBRE: usize = GRUPOS.len() - 1;
const CRIADOR: &str = "Caio Nunes";

/// Uma linha: o grupo e o lugar nele.
type Qual = (usize, usize);

fn linha(q: Qual) -> &'static Linha {
    &GRUPOS[q.0].2[q.1]
}
/// As de um grupo ou, com algo na busca, as de todos que o têm no nome, nas opções ou nas outras palavras.
fn vistas(grupo: usize, busca: &str) -> Vec<Qual> {
    let todas = GRUPOS.iter().enumerate().flat_map(|(g, (_, _, l))| (0..l.len()).map(move |i| (g, i)));
    if busca.trim().is_empty() {
        return todas.filter(|q| q.0 == grupo).collect();
    }
    let texto = |q: Qual| {
        let l = linha(q);
        let opcoes = if let Tipo::Escolha(v) = l.tipo { v.iter().map(|n| t(n)).collect::<Vec<_>>().join(" ") } else { String::new() };
        format!("{} {} {} {opcoes}", t(GRUPOS[q.0].0), t(l.nome), t(l.palavras))
    };
    todas.filter(|q| acha(&texto(*q), busca)).collect()
}

impl Linha {
    fn quantos(&self) -> usize {
        match self.tipo {
            Tipo::Escolha(v) => v.len(),
            Tipo::Cores => CORES.len(),
            Tipo::Desliza(de, ate, passo, _) => usize::from((ate - de) / passo) + 1,
            Tipo::Liga => 2,
            Tipo::Lingua => doca_idioma::todos().len(),
            Tipo::Restaura | Tipo::Mapa | Tipo::Sobre | Tipo::Atualiza | Tipo::Abre(..) => 1,
            Tipo::Juntar => JUNCOES.len(),
        }
    }
    fn alta(&self) -> f32 {
        match self.tipo {
            Tipo::Mapa => 4.0 * LINHA,
            Tipo::Sobre => 2.0 * LINHA,
            _ => LINHA,
        }
    }
    /// Onde se mexe nela, na linha em `a`.
    fn controle(&self, a: Rect) -> Rect {
        match self.tipo {
            Tipo::Liga => rect(a.right() - 40.0, a.cy() - 11.0, 40.0, 22.0),
            // O nome fica embaixo, com a dica.
            Tipo::Mapa => {
                let h = a.h - 32.0;
                a.center((h * 16.0 / 9.0).round(), h).offset(0.0, -10.0)
            }
            Tipo::Sobre => a,
            Tipo::Lingua | Tipo::Restaura | Tipo::Atualiza | Tipo::Abre(..) => rect(a.right() - 140.0, a.cy() - 15.0, 140.0, 30.0),
            // À direita fica o valor.
            Tipo::Desliza(..) => rect(a.right() - 272.0, a.cy() - 15.0, 226.0, 30.0),
            _ => rect(a.right() - 272.0, a.cy() - 15.0, 272.0, 30.0),
        }
    }
    /// O valor do deslizante com o ponteiro em `x`, mesmo fora dele.
    fn no_trilho(&self, x: f32) -> usize {
        let (c, n) = (self.controle(area(0)), self.quantos() - 1);
        // O botão não passa das pontas.
        ((x - c.x - 9.0) / (c.w - 18.0) * n as f32).round().clamp(0.0, n as f32) as usize
    }
}

/// A linha que aparece na posição `i`.
fn area(i: usize) -> Rect {
    rect(LATERAL + M, TOPO + i as f32 * LINHA, LARGURA - LATERAL - 2.0 * M, LINHA)
}
/// O botão de restaurar, sempre à vista no pé da lateral.
const RESTAURA: Rect = rect(10.0, ALTURA - 50.0, LATERAL - 20.0, 36.0);
fn area_do_grupo(i: usize) -> Rect {
    rect(10.0, TOPO + i as f32 * 40.0, LATERAL - 20.0, 36.0)
}

/// O que há sob o ponteiro.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Alvo {
    /// A linha e o valor que ela passaria a ter.
    Valor(Qual, usize),
    Grupo(usize),
    Mapa(Qual),
    Busca,
    Restaurar,
    Fechar,
}

pub struct Ajustes {
    pub d: Rc<Interno>,
}

pub struct Interno {
    gfx: Rc<Gfx>,
    acao: Rc<dyn Fn(AcaoDock)>,
    janela: HWND,
    raiz: ContainerVisual,
    _alvo: DesktopWindowTarget,
    aberto: Cell<bool>,
    /// Só para o exemplo: aparece sem tomar o teclado de quem está usando o computador.
    pub discreto: Cell<bool>,
    antes: Cell<HWND>,
    /// Nunca emprestado enquanto se chama o Windows ou `acao`.
    est: RefCell<Estado>,
}

struct Estado {
    escala: f32,
    o: Opcoes,
    atualizacao: Atualizacao,
    /// O que está vestido, para só refazer o vidro quando ele muda.
    amb: Option<Ambiente>,
    p: Palette,
    camada: Option<Layer>,
    _estilo: Option<GlassStyle>,
    _vidro: Option<Glass>,
    sob: Option<Alvo>,
    apertado: Option<Alvo>,
    /// O maior tamanho que cabe na tela agora.
    maximo: u8,
    /// Na miniatura, se é a do relógio que está escolhida, e o meio dela enquanto está na mão.
    do_relogio: bool,
    na_mao: Option<(f32, f32)>,
    /// Do meio da barra ao ponteiro que a pegou.
    pega: (f32, f32),
    /// O primeiro clique em restaurar já foi.
    certeza: bool,
    grupo: usize,
    busca: Edicao,
    /// Quanto do começo da busca ficou para fora do campo.
    sobra: Cell<f32>,
    cursor: Option<Caret>,
    /// Quantas linhas já passaram para cima.
    rol: usize,
    /// A linha em que o teclado mexe; sem nenhuma, ele escreve na busca.
    foco: Option<Qual>,
}

impl Ajustes {
    pub fn novo(gfx: &Rc<Gfx>, acao: Rc<dyn Fn(AcaoDock)>) -> Result<Ajustes> {
        let _dpi = Dpi::novo();
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let classe = w!("DocaAjustes");
            let c = WNDCLASSW { lpfnWndProc: Some(recebe), hInstance: inst, lpszClassName: classe, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let janela =
                CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, classe, &HSTRING::from(t("Configurações da Doca")), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
            let sim = BOOL(1);
            let _ = DwmSetWindowAttribute(janela, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
            let _ = DwmSetWindowAttribute(janela, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const BOOL as _, 4);
            let monta = || -> Result<Ajustes> {
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(janela, true)?;
                let raiz = gfx.compositor.CreateContainerVisual()?;
                alvo.SetRoot(&raiz)?;
                let est = Estado {
                    escala: 1.0,
                    o: Opcoes::default(),
                    atualizacao: Atualizacao::default(),
                    amb: None,
                    p: Palette::new(true, Color::WHITE, 0.7),
                    camada: None,
                    _estilo: None,
                    _vidro: None,
                    sob: None,
                    apertado: None,
                    maximo: *TAMANHOS.end(),
                    do_relogio: false,
                    na_mao: None,
                    pega: (0.0, 0.0),
                    certeza: false,
                    grupo: 0,
                    busca: Edicao::default(),
                    sobra: Cell::new(0.0),
                    cursor: None,
                    rol: 0,
                    foco: None,
                };
                Ok(Ajustes {
                    d: Rc::new(Interno {
                        gfx: gfx.clone(),
                        acao,
                        janela,
                        raiz,
                        _alvo: alvo,
                        aberto: Cell::new(false),
                        discreto: Cell::new(false),
                        antes: Cell::new(HWND::default()),
                        est: RefCell::new(est),
                    }),
                })
            };
            let a = monta().inspect_err(|_| {
                let _ = DestroyWindow(janela);
            })?;
            SetWindowLongPtrW(janela, GWLP_USERDATA, Rc::as_ptr(&a.d) as isize);
            Ok(a)
        }
    }

    pub fn aberto(&self) -> bool {
        self.d.aberto.get()
    }

    /// Abre no meio do monitor, acima de `topo`, o alto da dock em pixels físicos.
    pub fn abrir(&self, amb: Ambiente, topo: i32, p: Palette, o: Opcoes, maximo: u8, sobre: bool) -> Result<()> {
        let d = &self.d;
        let teto = amb.fundo - amb.altura;
        // Numa tela baixa ela encolhe inteira.
        let k = amb.escala.min((topo - teto) as f32 / (ALTURA + 24.0));
        {
            let e = &mut *d.est.borrow_mut();
            (e.escala, e.o, e.sob, e.apertado, e.foco, e.rol) = (k, o, None, None, None, 0);
            e.busca = Edicao::default();
            (e.maximo, e.certeza) = (maximo, false);
            if sobre {
                e.grupo = SOBRE;
            }
            e.vestir(d, amb, p)?;
        }
        let _dpi = Dpi::novo();
        let (w, h) = d.tamanho(k);
        let x = amb.x + (amb.largura - w) / 2;
        let y = teto + (topo - teto - h) / 2;
        d.aberto.set(true);
        unsafe {
            d.antes.set(GetForegroundWindow());
            let _ = SetWindowPos(d.janela, Some(HWND_TOPMOST), x, y, w, h, SWP_NOOWNERZORDER);
            if d.discreto.get() {
                let _ = ShowWindow(d.janela, SW_SHOWNOACTIVATE);
            } else {
                let _ = ShowWindow(d.janela, SW_SHOW);
                let _ = SetForegroundWindow(d.janela);
                let _ = SetFocus(Some(d.janela));
            }
        }
        if d.aberto.get() {
            let mov = Motion { reduced: amb.calmo, ..Default::default() };
            d.raiz.SetCenterPoint(Vector3 { X: w as f32 / 2.0, Y: h as f32, Z: 0.0 })?;
            go(&d.raiz, h!("Offset.Y"), Some(16.0 * k), 0.0, mov.panel(), JA)?;
            scale(&d.raiz, Some(0.96), 1.0, mov.panel(), JA)?;
            fade(&d.raiz, Some(0.0), 1.0, mov.popover(), JA)?;
        }
        Ok(())
    }

    pub fn atualizacao(&self, a: &Atualizacao) {
        let e = &mut *self.d.est.borrow_mut();
        e.atualizacao = a.clone();
        let _ = e.pintar();
    }

    /// As opções que passaram a valer, venham daqui ou não.
    pub fn atualizar(&self, amb: Ambiente, p: Palette, o: Opcoes, maximo: u8) {
        if !self.aberto() {
            return;
        }
        let e = &mut *self.d.est.borrow_mut();
        (e.o, e.maximo) = (o, maximo);
        let igual = e.amb.is_some_and(|a| (a.jeito, a.escuro, a.transparente, a.destaque) == (amb.jeito, amb.escuro, amb.transparente, amb.destaque));
        let _ = if igual { e.pintar() } else { e.vestir(&self.d, amb, p) };
    }
}

impl Drop for Ajustes {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.janela, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.janela);
        }
    }
}

impl Estado {
    /// O vidro e a pintura de novo, no lugar dos que estavam.
    fn vestir(&mut self, d: &Interno, amb: Ambiente, p: Palette) -> Result<()> {
        let k = self.escala;
        let (w, h) = d.tamanho(k);
        let fundo = if amb.transparente { Backdrop::Live } else { Backdrop::Solid };
        let estilo = GlassStyle::new(&d.gfx, fundo, k, if amb.escuro { 0.85 } else { 0.5 })?;
        let vidro = Glass::new(&d.gfx, (w as f32, h as f32))?;
        vidro.style(&estilo, &p)?;
        vidro.show()?;
        vidro.move_to(Shape { rect: rect(MARGEM, MARGEM, LARGURA, ALTURA).scale(k), radius: Ambiente { escala: k, ..amb }.canto(22.0, ALTURA) }, None)?;
        let camada = d.gfx.layer()?;
        camada.visual.SetOffset(Vector3 { X: (MARGEM * k).round(), Y: (MARGEM * k).round(), Z: 0.0 })?;
        let cursor = Caret::new(&d.gfx, p.text)?;
        camada.visual.Children()?.InsertAtTop(&cursor.visual)?;
        vidro.content.Children()?.InsertAtTop(&camada.visual)?;
        d.raiz.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
        let filhos = d.raiz.Children()?;
        filhos.RemoveAll()?;
        filhos.InsertAtTop(&vidro.root)?;
        (self.amb, self.p) = (Some(amb), p);
        self.cursor = Some(cursor);
        (self.camada, self._estilo, self._vidro) = (Some(camada), Some(estilo), Some(vidro));
        self.pintar()
    }

    /// As opções com o tamanho que a dock tem de verdade.
    fn valendo(&self) -> Opcoes {
        Opcoes { tamanho: self.o.tamanho.min(self.maximo), ..self.o }
    }
    fn vistas(&self) -> Vec<Qual> {
        vistas(self.grupo, &self.busca.texto)
    }
    fn em(&self, x: f32, y: f32) -> Option<Alvo> {
        if X.contains(x, y) {
            return Some(Alvo::Fechar);
        }
        if BUSCA.contains(x, y) {
            return Some(Alvo::Busca);
        }
        if RESTAURA.contains(x, y) {
            return Some(Alvo::Restaurar);
        }
        if let Some(i) = (0..GRUPOS.len()).find(|&i| area_do_grupo(i).contains(x, y)) {
            return Some(Alvo::Grupo(i));
        }
        let (q, a) = self.lugares(self.rol).into_iter().find(|(_, a)| a.contains(x, y))?;
        let l = linha(q);
        let c = l.controle(a);
        let v = match l.tipo {
            Tipo::Liga => 1 - (l.ler)(&self.o),
            _ if !c.contains(x, y) => return None,
            Tipo::Sobre => return None,
            Tipo::Mapa => return Some(Alvo::Mapa(q)),
            Tipo::Lingua => 0,
            Tipo::Desliza(..) => l.no_trilho(x),
            _ => c.columns(l.quantos(), 0.0).iter().position(|r| r.contains(x, y))?,
        };
        Some(Alvo::Valor(q, v))
    }
    /// As linhas que aparecem com `rol` delas para cima, e onde.
    fn lugares(&self, rol: usize) -> Vec<(Qual, Rect)> {
        let (mut y, fim) = (TOPO, TOPO + CABEM as f32 * LINHA + 0.5);
        let mut v = vec![];
        for q in self.vistas().into_iter().skip(rol) {
            let a = Rect { y, h: linha(q).alta(), ..area(0) };
            if a.bottom() > fim {
                break;
            }
            y = a.bottom();
            v.push((q, a));
        }
        v
    }
    fn mapa(&self, q: Qual) -> Option<Rect> {
        self.lugares(self.rol).into_iter().find(|l| l.0 == q).map(|(q, a)| linha(q).controle(a))
    }
    /// Mexe na busca; se o texto mudou, a lista recomeça.
    fn editar(&mut self, f: impl FnOnce(&mut Edicao) -> bool) {
        let antes = self.busca.clone();
        self.busca.numa_busca(f);
        if self.busca.texto != antes.texto {
            self.rol = 0;
        }
        self.foco = None;
        let _ = self.pintar();
    }
    fn rolar(&mut self, por: isize) {
        let n = self.vistas().len();
        // Só até a última aparecer.
        let fim = (0..n).find(|&r| self.lugares(r).len() == n - r).unwrap_or(0);
        self.rol = self.rol.saturating_add_signed(por).min(fim);
        self.sob = None;
        let _ = self.pintar();
    }
    fn focar(&mut self, i: usize) {
        self.foco = self.vistas().get(i).copied();
        self.rol = self.rol.min(i);
        while self.rol + self.lugares(self.rol).len() <= i && self.rol < i {
            self.rol += 1;
        }
        let _ = self.pintar();
    }

    fn pintar(&self) -> Result<()> {
        let Some(camada) = &self.camada else { return Ok(()) };
        let (p, vistas, buscando) = (&self.p, self.vistas(), !self.busca.texto.is_empty());
        let mut onde = None;
        camada.paint(LARGURA, ALTURA, self.escala, |q| {
            q.fill(rect(LATERAL, 0.0, 1.0, ALTURA), 0.0, p.line);
            q.text(t("Configurações"), rect(M, 16.0, LATERAL - M, 30.0), letra(16.0, 600, Align::Left, p.text));
            for (i, (nome, icone, _)) in GRUPOS.iter().enumerate() {
                let (a, este) = (area_do_grupo(i), i == self.grupo && !buscando);
                if este || self.sob == Some(Alvo::Grupo(i)) {
                    q.fill(a, 10.0, if este { p.raised } else { p.glow });
                }
                q.icon(*icone, rect(a.x + 6.0, a.y, 26.0, a.h), 15.0, if este { p.accent } else { p.text });
                q.text(t(nome), rect(a.x + 38.0, a.y, a.w - 42.0, a.h - 1.0), letra(12.5, if este { 600 } else { 400 }, Align::Left, p.text));
            }
            if self.sob == Some(Alvo::Restaurar) || self.certeza {
                q.fill(RESTAURA, 10.0, if self.certeza { p.bad.alpha(0.22) } else { p.glow });
            }
            let cor = if self.certeza { p.bad } else { p.dim };
            q.icon('\u{E777}', rect(RESTAURA.x + 6.0, RESTAURA.y, 26.0, RESTAURA.h), 14.0, cor);
            q.text(
                t(if self.certeza { "Restaurar mesmo?" } else { "Restaurar" }),
                rect(RESTAURA.x + 38.0, RESTAURA.y, RESTAURA.w - 42.0, RESTAURA.h - 1.0),
                letra(12.5, if self.certeza { 600 } else { 400 }, Align::Left, cor),
            );
            if self.sob == Some(Alvo::Fechar) {
                q.fill(X, 9.0, p.track);
            }
            q.icon('\u{E711}', X, 11.0, p.dim);

            q.fill(BUSCA, 10.0, p.well);
            if self.foco.is_none() {
                q.stroke(BUSCA, 10.0, 1.2, p.accent.alpha(0.6));
            }
            q.icon('\u{E721}', rect(BUSCA.x + 4.0, BUSCA.y, 26.0, BUSCA.h), 12.5, p.dim);
            let ate = |q: &Painter, i: usize| q.measure(&self.busca.texto[..i], 13.0, 400);
            let (larga, cursor, marcado) = (ate(q, self.busca.texto.len()), ate(q, self.busca.cursor), self.busca.selecao());
            let sobra = self.sobra.get().min(cursor).max(cursor - CAMPO.w).clamp(0.0, (larga - CAMPO.w).max(0.0));
            self.sobra.set(sobra);
            q.clip(CAMPO);
            if buscando {
                if !marcado.is_empty() {
                    let x = ate(q, marcado.start);
                    q.fill(rect(CAMPO.x - sobra + x, CAMPO.y + 7.0, ate(q, marcado.end) - x, CAMPO.h - 14.0), 4.0, p.accent.alpha(0.35));
                }
                q.text(&self.busca.texto, rect(CAMPO.x - sobra, CAMPO.y, larga + 8.0, CAMPO.h - 1.0), letra(13.0, 400, Align::Left, p.text));
            } else {
                q.text(t("Buscar uma configuração"), rect(CAMPO.x + 2.0, CAMPO.y, CAMPO.w, CAMPO.h - 1.0), letra(13.0, 400, Align::Left, p.faint));
            }
            q.unclip();
            onde = Some(rect(CAMPO.x + cursor - sobra, CAMPO.cy() - 8.5, 1.5, 17.0));

            if vistas.is_empty() {
                q.text(t("Nada com esse nome"), rect(LATERAL, TOPO + 60.0, LARGURA - LATERAL, 24.0), letra(14.0, 400, Align::Center, p.dim));
            }
            let lugares = self.lugares(self.rol);
            lugares.iter().for_each(|&(v, a)| self.linha(q, v, a, buscando));
            if lugares.len() < vistas.len() {
                let (alta, n) = (CABEM as f32 * LINHA, vistas.len() as f32);
                q.fill(rect(LARGURA - 8.0, TOPO + alta * self.rol as f32 / n, 3.0, alta * lugares.len() as f32 / n), 1.5, p.faint);
            }
        })?;
        if let (Some(c), Some(r)) = (&self.cursor, onde) {
            c.visual.SetIsVisible(self.foco.is_none())?;
            c.place(r.scale(self.escala))?;
        }
        Ok(())
    }

    fn linha(&self, q: &Painter, qual: Qual, a: Rect, com_grupo: bool) {
        let (p, l) = (&self.p, linha(qual));
        let c = l.controle(a);
        let agora = (l.ler)(&self.valendo());
        let sob = match self.sob {
            Some(Alvo::Valor(j, v)) if j == qual => Some(v),
            _ => None,
        };
        if self.foco == Some(qual) {
            q.stroke(a.inset(-8.0, 3.0), 9.0, 1.5, p.accent);
        }
        if let Tipo::Mapa = l.tipo {
            return self.pinta_mapa(q, c, a);
        }
        if let Tipo::Sobre = l.tipo {
            q.text(concat!("Doca ", env!("CARGO_PKG_VERSION")), rect(a.x, a.y + 4.0, a.w, 30.0), letra(20.0, 600, Align::Left, p.text));
            q.text(&tf("Criada por {}", &[&CRIADOR]), rect(a.x, a.y + 35.0, a.w, 20.0), letra(13.0, 400, Align::Left, p.text));
            q.text(t("Gratuita e de código aberto, sob a licença MIT"), rect(a.x, a.y + 55.0, a.w, 20.0), letra(12.0, 400, Align::Left, p.dim));
            return;
        }
        let como = match &self.atualizacao {
            _ if !matches!(l.tipo, Tipo::Atualiza) => "",
            Atualizacao::NaoProcurou => t("Ainda não procurei hoje"),
            Atualizacao::Procurando => t("Procurando…"),
            Atualizacao::EmDia => t("Esta é a versão mais nova"),
            Atualizacao::Ha(v) => &tf("A versão {} está pronta para instalar", &[v]),
            Atualizacao::Instalando => t("Baixando e conferindo. A Doca vai reabrir"),
            Atualizacao::Falhou(e) => e,
        };
        let embaixo = if como.is_empty() && com_grupo { t(GRUPOS[qual.0].0) } else { como };
        let com_grupo = !embaixo.is_empty();
        let sobe = if com_grupo { 8.0 } else { 0.0 };
        q.text(t(l.nome), rect(a.x, a.y - sobe, c.x - a.x - 8.0, a.h), letra(13.0, 400, Align::Left, p.text));
        if com_grupo {
            q.text(embaixo, rect(a.x, a.y + 9.0, c.x - a.x - 8.0, a.h), letra(10.5, 400, Align::Left, p.faint));
        }
        match l.tipo {
            Tipo::Escolha(nomes) => {
                q.fill(c, 9.0, p.well);
                for (v, (r, nome)) in c.columns(nomes.len(), 0.0).into_iter().zip(nomes).enumerate() {
                    let r = r.inset(2.5, 2.5);
                    if v == agora {
                        q.fill(r, 7.0, p.accent);
                    } else if sob == Some(v) {
                        q.fill(r, 7.0, p.track);
                    }
                    let (peso, cor) = if v == agora { (600, p.on_accent) } else { (400, p.text) };
                    if nome.is_empty() {
                        q.circle(r.cx(), r.cy(), 2.5, cor.alpha(if v == agora { 1.0 } else { 0.4 }));
                    }
                    q.text(t(nome), r, letra(12.0, peso, Align::Center, cor));
                }
            }
            Tipo::Cores => {
                let x = a.x + q.measure(t(l.nome), 13.0, 400) + 8.0;
                q.text(t(CORES[sob.unwrap_or(agora)].1), rect(x, a.y - sobe, c.x - x - 4.0, a.h), letra(11.0, 400, Align::Left, p.dim));
                for (v, r) in c.columns(CORES.len(), 0.0).into_iter().enumerate() {
                    let (x, y) = r.center_point();
                    match (tom(CORES[v].0), CORES[v].0) {
                        (Some(cor), _) => q.circle(x, y, 9.5, cor),
                        (None, qual) => {
                            q.circle(x, y, 9.5, p.track);
                            q.icon(if qual == Cor::Capa { '\u{EC4F}' } else { '\u{E711}' }, r.center(20.0, 20.0), if qual == Cor::Capa { 11.0 } else { 8.0 }, p.text);
                        }
                    }
                    if v == agora || sob == Some(v) {
                        q.stroke(r.center(27.0, 27.0), 13.5, 2.0, if v == agora { p.text } else { p.faint });
                    }
                }
            }
            Tipo::Desliza(de, ate, _, valor) => {
                let v = valor(&self.valendo());
                let trilho = rect(c.x, c.cy() - 2.5, c.w, 5.0);
                let x = c.x + 9.0 + (c.w - 18.0) * (f32::from(v.clamp(de, ate) - de) / f32::from(ate - de));
                q.fill(trilho, 2.5, p.text.alpha(if p.dark { 0.17 } else { 0.13 }));
                q.fill(rect(c.x, trilho.y, x - c.x, trilho.h), 2.5, p.accent);
                q.circle(x, c.cy(), 9.0, Color::BLACK.alpha(if p.dark { 0.30 } else { 0.22 }));
                q.circle(x, c.cy(), 8.0, Color::WHITE);
                q.text(&format!("{v}%"), rect(c.right(), c.y, a.right() - c.right(), c.h), letra(12.0, 400, Align::Right, p.dim));
            }
            Tipo::Mapa | Tipo::Sobre => {}
            Tipo::Juntar => {
                q.fill(c, 9.0, p.well);
                let em_pe = self.o.lado.em_pe();
                for (v, r) in c.columns(JUNCOES.len(), 0.0).into_iter().enumerate() {
                    let r = r.inset(2.5, 2.5);
                    if v == agora {
                        q.fill(r, 7.0, p.accent);
                    } else if sob == Some(v) {
                        q.fill(r, 7.0, p.track);
                    }
                    let cor = if v == agora { p.on_accent } else { p.text };
                    // A dos ícones cheia, e a do relógio, menor e mais clara, do lado dela.
                    let (bw, bh, rw, rh) = if em_pe { (5.0, 12.5, 4.0, 6.0) } else { (20.0, 6.0, 9.0, 4.5) };
                    let vao = if v == 0 { 3.0 } else { 1.0 };
                    let (dx, dy) = match v {
                        1 => (0.0, -1.0),
                        2 => (0.0, 1.0),
                        3 => (-1.0, 0.0),
                        4 => (1.0, 0.0),
                        _ if em_pe => (0.0, 1.0),
                        _ => (1.0, 0.0),
                    };
                    let (sx, sy) = (dx * ((bw + rw) / 2.0 + vao), dy * ((bh + rh) / 2.0 + vao));
                    let (cx, cy) = (r.cx() - sx / 2.0, r.cy() - sy / 2.0);
                    q.fill(rect(cx - bw / 2.0, cy - bh / 2.0, bw, bh), 2.0, cor);
                    q.fill(rect(cx + sx - rw / 2.0, cy + sy - rh / 2.0, rw, rh), 1.5, cor.alpha(0.6));
                }
            }
            Tipo::Restaura => {
                q.fill(
                    c,
                    9.0,
                    if self.certeza {
                        p.bad.alpha(0.22)
                    } else if sob.is_some() {
                        p.raised
                    } else {
                        p.track
                    },
                );
                q.text(t(if self.certeza { "Restaurar mesmo?" } else { "Restaurar" }), c, letra(12.0, 600, Align::Center, if self.certeza { p.bad } else { p.text }));
            }
            Tipo::Lingua => {
                q.fill(c, 9.0, if sob.is_some() { p.raised } else { p.track });
                q.text(doca_idioma::todos()[agora].1, rect(c.x + 14.0, c.y, c.w - 40.0, c.h), letra(12.0, 600, Align::Left, p.text));
                q.icon('\u{E70D}', rect(c.right() - 28.0, c.y, 16.0, c.h), 9.0, p.dim);
            }
            Tipo::Atualiza | Tipo::Abre(..) => {
                let ha = matches!(self.atualizacao, Atualizacao::Ha(_));
                let (nome, forte, parado) = match l.tipo {
                    Tipo::Abre(nome, _) => (t(nome), false, false),
                    _ => (t(if ha { "Atualizar" } else { "Procurar" }), ha, matches!(self.atualizacao, Atualizacao::Procurando | Atualizacao::Instalando)),
                };
                q.fill(c, 9.0, if forte { p.accent } else { p.track });
                if sob.is_some() && !parado {
                    q.fill(c, 9.0, p.glow);
                }
                let cor = if forte { p.on_accent } else { p.text };
                q.text(nome, c, letra(12.0, 600, Align::Center, if parado { p.faint } else { cor }));
            }
            Tipo::Liga => {
                let ligado = agora == 1;
                q.fill(c, 11.0, if ligado { p.accent } else { p.text.alpha(0.20) });
                if sob.is_some() {
                    q.fill(c, 11.0, p.glow);
                }
                q.circle(if ligado { c.right() - 11.0 } else { c.x + 11.0 }, c.cy(), 8.0, if ligado { p.on_accent } else { Color::WHITE });
            }
        }
    }

    fn pinta_mapa(&self, q: &Painter, c: Rect, a: Rect) {
        let p = &self.p;
        q.fill_gradient(c, 9.0, &[(0.0, p.accent.mix(Color::BLACK, 0.45).alpha(0.55)), (1.0, p.accent.mix(Color::BLACK, 0.7).alpha(0.55))], false);
        q.stroke(c, 9.0, 1.2, p.text.alpha(0.28));
        for i in 0..25 {
            let (x, y) = ((i % 5) as f32 / 4.0, (i / 5) as f32 / 4.0);
            q.circle(c.x + 14.0 + x * (c.w - 28.0), c.y + 12.0 + y * (c.h - 24.0), 1.3, Color::WHITE.alpha(0.22));
        }
        let barra = |r: Rect, relogio: bool, forca: f32| {
            let redondo = r.w.min(r.h) / 2.6;
            // A que se esconde fica apagada; a recolhida, com um ícone ou só a hora.
            let modo = self.o.modo(relogio);
            let forca = if modo == Recolher::Esconder { 0.4 * forca } else { forca };
            q.fill(r, redondo, Color::WHITE.alpha(if relogio { 0.62 } else { 0.92 } * forca));
            // Os ícones, para se saber qual é qual.
            let n = match (relogio, modo) {
                (true, _) => 0,
                (_, Recolher::Um) => 1,
                _ => 6,
            };
            for i in 0..n {
                let t = (i as f32 + 0.5) / n as f32;
                let (x, y) = if r.w > r.h { (r.x + 4.0 + t * (r.w - 8.0), r.cy()) } else { (r.cx(), r.y + 4.0 + t * (r.h - 8.0)) };
                q.fill(rect(x - 3.0, y - 3.0, 6.0, 6.0), 1.8, p.accent.alpha(forca));
            }
        };
        let barras = mini(&self.o, c);
        for (i, r) in barras.into_iter().enumerate() {
            let relogio = i == 1;
            let na_mao = self.na_mao.filter(|_| relogio == self.do_relogio);
            barra(r, relogio, if na_mao.is_some() { 0.3 } else { 1.0 });
            if relogio == self.do_relogio && na_mao.is_none() {
                q.stroke(r.inset(-2.5, -2.5), r.w.min(r.h) / 2.0, 1.5, p.accent.mix(Color::WHITE, 0.35));
            }
        }
        if let Some((x, y)) = self.na_mao {
            let i = usize::from(self.do_relogio);
            let destino = mini(&solta_na_mini(&self.o, c, self.do_relogio, (x, y)), c)[i];
            q.fill(destino, 4.0, p.accent.alpha(0.55));
            let r = barras[i];
            barra(rect(x - r.w / 2.0, y - r.h / 2.0, r.w, r.h), self.do_relogio, 0.9);
        }
        q.text(t("Arraste uma barra, ou clique num ponto. Encoste uma na outra para juntar."), rect(a.x, c.bottom() + 3.0, a.w, 20.0), letra(11.0, 400, Align::Center, p.dim));
    }

    /// As opções com a linha `qual` neste valor, se isso muda algo.
    fn por(&mut self, qual: Qual, v: usize) -> Option<Opcoes> {
        let l = linha(qual);
        if (l.ler)(&self.valendo()) == v {
            return None;
        }
        let antes = self.o;
        (l.por)(&mut self.o, v);
        if self.o.tamanho != antes.tamanho {
            self.o.tamanho = self.o.tamanho.min(self.maximo);
        }
        if self.o == antes {
            return None;
        }
        let _ = self.pintar();
        Some(self.o)
    }
}

fn letra(size: f32, weight: u16, align: Align, color: Color) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}

impl Interno {
    /// Da janela, com o lugar da sombra.
    fn tamanho(&self, k: f32) -> (i32, i32) {
        (((LARGURA + 2.0 * MARGEM) * k).round() as i32, ((ALTURA + 2.0 * MARGEM) * k).round() as i32)
    }

    fn fechar(&self) {
        if !self.aberto.replace(false) {
            return;
        }
        unsafe {
            let antes = self.antes.take();
            if GetForegroundWindow() == self.janela && !antes.is_invalid() {
                let _ = SetForegroundWindow(antes);
            }
            let _ = ShowWindow(self.janela, SW_HIDE);
        }
    }

    /// Tudo como veio, menos os fixados e as pastas, que não são configuração. O primeiro clique só pergunta.
    fn restaurar(&self) {
        let o = {
            let e = &mut *self.est.borrow_mut();
            let certeza = std::mem::replace(&mut e.certeza, true);
            if certeza {
                (e.o, e.certeza) = (Opcoes::default(), false);
            }
            let _ = e.pintar();
            certeza.then_some(e.o)
        };
        if let Some(o) = o {
            (self.acao)(AcaoDock::Opcoes(o));
        }
    }
    /// Vale o que a miniatura diz.
    fn muda_para(&self, o: Opcoes) {
        let mudou = {
            let e = &mut *self.est.borrow_mut();
            let mudou = e.o != o;
            (e.o, e.na_mao) = (o, None);
            let _ = e.pintar();
            mudou
        };
        if mudou {
            (self.acao)(AcaoDock::Opcoes(o));
        }
    }
    fn mudar(&self, qual: Qual, v: usize) {
        if matches!(linha(qual).tipo, Tipo::Restaura) {
            return self.restaurar();
        }
        let pedido = match linha(qual).tipo {
            Tipo::Abre(_, pagina) => Some(AcaoDock::AbrirPagina(pagina)),
            Tipo::Atualiza => match self.est.borrow().atualizacao {
                Atualizacao::Procurando | Atualizacao::Instalando => return,
                Atualizacao::Ha(_) => Some(AcaoDock::Atualizar),
                _ => Some(AcaoDock::ProcurarAtualizacao),
            },
            _ => None,
        };
        if let Some(a) = pedido {
            return (self.acao)(a);
        }
        let nova = self.est.borrow_mut().por(qual, v);
        if let Some(o) = nova {
            (self.acao)(AcaoDock::Opcoes(o));
        }
    }
    /// O menu das línguas, embaixo do botão da linha `q`.
    fn escolher_lingua(&self, q: Qual) {
        let (o, k, escuro, botao) = {
            let e = self.est.borrow();
            let Some(a) = e.lugares(e.rol).into_iter().find(|l| l.0 == q).map(|l| l.1) else { return };
            (e.o, e.escala, e.p.dark, linha(q).controle(a))
        };
        let mut p = POINT { x: ((botao.cx() + MARGEM) * k) as i32, y: ((botao.bottom() + MARGEM + 4.0) * k) as i32 };
        let _dpi = Dpi::novo();
        unsafe {
            let _ = ClientToScreen(self.janela, &mut p);
        }
        let linhas = doca_idioma::todos().into_iter().enumerate().map(|(i, (l, nome))| menu::Linha::Marca(nome.into(), l == o.idioma, i)).collect();
        if let Some(i) = menu::abrir(self.janela, linhas, (p.x, p.y), Lado::Cima, escuro) {
            self.mudar(q, i);
        }
    }
    /// O lugar no texto da busca mais perto de `x`.
    fn cursor_em(&self, x: f32, marcar: bool) {
        let e = &mut *self.est.borrow_mut();
        let n = self.gfx.shared.char_at(&e.busca.texto, 13.0, 400, x - CAMPO.x + e.sobra.get());
        let i = e.busca.texto.char_indices().nth(n).map_or(e.busca.texto.len(), |(i, _)| i);
        e.editar(|b| b.ir(i, marcar));
    }

    fn mover(&self, x: f32, y: f32) {
        let apertado = self.est.borrow().apertado;
        match apertado {
            Some(Alvo::Valor(q, _)) if matches!(linha(q).tipo, Tipo::Desliza(..)) => return self.mudar(q, linha(q).no_trilho(x)),
            Some(Alvo::Busca) => return self.cursor_em(x, true),
            Some(Alvo::Mapa(q)) => {
                let e = &mut *self.est.borrow_mut();
                let Some(c) = e.mapa(q) else { return };
                // Só o clique não a tira do lugar.
                let (px, py) = (x - e.pega.0, y - e.pega.1);
                let r = mini(&e.o, c)[usize::from(e.do_relogio)];
                if e.na_mao.is_some() || (px - r.cx()).hypot(py - r.cy()) > 3.0 {
                    let dentro = c.inset(r.w / 2.0, r.h / 2.0);
                    e.na_mao = Some((px.clamp(dentro.x, dentro.right()), py.clamp(dentro.y, dentro.bottom())));
                    let _ = e.pintar();
                }
                return;
            }
            _ => {
                let e = &mut *self.est.borrow_mut();
                let sob = e.em(x, y);
                if std::mem::replace(&mut e.sob, sob) != sob {
                    let _ = e.pintar();
                }
            }
        }
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.janela, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    fn descer(&self, x: f32, y: f32) {
        if !rect(0.0, 0.0, LARGURA, ALTURA).contains(x, y) {
            return self.fechar();
        }
        let alvo = {
            let e = &mut *self.est.borrow_mut();
            e.apertado = e.em(x, y);
            e.certeza &= match e.apertado {
                Some(Alvo::Restaurar) => true,
                Some(Alvo::Valor(q, _)) => matches!(linha(q).tipo, Tipo::Restaura),
                _ => false,
            };
            e.foco = None;
            let _ = e.pintar();
            e.apertado
        };
        unsafe { SetCapture(self.janela) };
        match alvo {
            Some(Alvo::Valor(q, v)) if matches!(linha(q).tipo, Tipo::Desliza(..)) => self.mudar(q, v),
            Some(Alvo::Mapa(q)) => {
                let e = &mut *self.est.borrow_mut();
                let Some(c) = e.mapa(q) else { return };
                let barras = mini(&e.o, c);
                let sob = barras.iter().rposition(|r| r.inset(-4.0, -4.0).contains(x, y));
                match sob {
                    Some(i) => {
                        e.do_relogio = i == 1;
                        e.pega = (x - barras[i].cx(), y - barras[i].cy());
                    }
                    // Num ponto vazio, a escolhida vai para lá.
                    None => (e.pega, e.na_mao) = ((0.0, 0.0), Some((x, y))),
                }
                let _ = e.pintar();
            }
            Some(Alvo::Busca) => self.cursor_em(x, unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0),
            _ => {}
        }
    }
    fn subir(&self, x: f32, y: f32) {
        let (era, alvo) = {
            let e = &mut *self.est.borrow_mut();
            (e.apertado.take(), e.em(x, y))
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        match era {
            Some(Alvo::Valor(q, _)) if era == alvo && matches!(linha(q).tipo, Tipo::Lingua) => self.escolher_lingua(q),
            Some(Alvo::Valor(q, v)) if era == alvo => self.mudar(q, v),
            Some(Alvo::Grupo(g)) if era == alvo => self.abre_grupo(g),
            Some(Alvo::Restaurar) if era == alvo => self.restaurar(),
            Some(Alvo::Mapa(q)) => {
                let nova = {
                    let e = self.est.borrow();
                    e.mapa(q).zip(e.na_mao).map(|(c, p)| solta_na_mini(&e.o, c, e.do_relogio, p))
                };
                if let Some(o) = nova {
                    self.muda_para(o);
                }
            }
            Some(Alvo::Fechar) if era == alvo => return self.fechar(),
            _ => {}
        }
        // Depois de mudar, sob o ponteiro há outro valor.
        self.mover(x, y);
    }
    fn abre_grupo(&self, g: usize) {
        let e = &mut *self.est.borrow_mut();
        (e.grupo, e.rol, e.foco) = (g, 0, None);
        e.busca = Edicao::default();
        let _ = e.pintar();
    }

    fn tecla(&self, vk: VIRTUAL_KEY) -> bool {
        let apertada = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (shift, ctrl) = (apertada(VK_SHIFT), apertada(VK_CONTROL));
        let (foco, o) = {
            let e = self.est.borrow();
            (e.foco, e.valendo())
        };
        if !matches!(vk, VK_RETURN | VK_SPACE) {
            self.est.borrow_mut().certeza = false;
        }
        match (vk, foco) {
            (VK_ESCAPE, _) => {
                let vazia = self.est.borrow().busca.texto.is_empty();
                if vazia {
                    self.fechar();
                } else {
                    self.est.borrow_mut().editar(|b| b.selecionar_tudo() | b.apagar(false, false));
                }
            }
            // Ctrl+Tab passa de grupo; Tab e as setas, de linha, e da primeira voltam para a busca.
            (VK_TAB, _) if ctrl => {
                let g = self.est.borrow().grupo;
                self.abre_grupo((g + if shift { GRUPOS.len() - 1 } else { 1 }) % GRUPOS.len());
            }
            // Na miniatura, as setas levam a barra escolhida, e o espaço escolhe a outra.
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN, Some(q)) if matches!(linha(q).tipo, Tipo::Mapa) => {
                let (mut o, relogio) = {
                    let e = self.est.borrow();
                    (e.o, e.do_relogio)
                };
                let (x, y) = ponto(&o, relogio);
                let vai = match vk {
                    VK_LEFT => (x.saturating_sub(1), y),
                    VK_RIGHT => ((x + 1).min(4), y),
                    VK_UP => (x, y.saturating_sub(1)),
                    _ => (x, (y + 1).min(4)),
                };
                por_no_ponto(&mut o, relogio, vai);
                self.muda_para(o);
            }
            (VK_SPACE | VK_RETURN, Some(q)) if matches!(linha(q).tipo, Tipo::Mapa) => {
                let e = &mut *self.est.borrow_mut();
                e.do_relogio = !e.do_relogio;
                let _ = e.pintar();
            }
            (VK_SPACE | VK_RETURN, Some(q)) if matches!(linha(q).tipo, Tipo::Lingua) => self.escolher_lingua(q),
            (VK_TAB | VK_UP | VK_DOWN, _) => {
                let sobe = vk == VK_UP || vk == VK_TAB && shift;
                let e = &mut *self.est.borrow_mut();
                let v = e.vistas();
                // A busca conta como a posição antes da primeira.
                let n = v.len() + 1;
                let i = foco.and_then(|f| v.iter().position(|q| *q == f)).map_or(0, |i| i + 1);
                match (i + if sobe { n - 1 } else { 1 }) % n {
                    0 => {
                        e.foco = None;
                        let _ = e.pintar();
                    }
                    i => e.focar(i - 1),
                }
            }
            (VK_LEFT | VK_RIGHT | VK_SPACE | VK_RETURN, Some(q)) => {
                let l = linha(q);
                let (v, n) = ((l.ler)(&o), l.quantos());
                self.mudar(
                    q,
                    match vk {
                        VK_LEFT => v.saturating_sub(1),
                        VK_RIGHT => (v + 1).min(n - 1),
                        _ if matches!(l.tipo, Tipo::Desliza(..)) => v,
                        _ => (v + 1) % n,
                    },
                );
            }
            (VK_LEFT | VK_RIGHT, None) => self.est.borrow_mut().editar(|b| b.andar(vk == VK_RIGHT, ctrl, shift)),
            (VK_HOME, None) => self.est.borrow_mut().editar(|b| b.ir(0, shift)),
            (VK_END, None) => self.est.borrow_mut().editar(|b| b.ir(b.texto.len(), shift)),
            (VK_DELETE, None) => self.est.borrow_mut().editar(|b| b.apagar(true, ctrl)),
            _ => return false,
        }
        true
    }
    fn escrever(&self, unidade: u16) {
        // O Windows já traduz Ctrl+letra.
        const CTRL_A: u16 = 1;
        const CTRL_C: u16 = 3;
        const APAGAR: u16 = 8;
        const CTRL_V: u16 = 22;
        const CTRL_X: u16 = 24;
        const CTRL_Z: u16 = 26;
        const APAGAR_PALAVRA: u16 = 127;
        let foco = self.est.borrow().foco.is_some();
        match unidade {
            // O espaço já mexeu na linha escolhida.
            32 if foco => {}
            CTRL_A => self.est.borrow_mut().editar(Edicao::selecionar_tudo),
            CTRL_Z => self.est.borrow_mut().editar(Edicao::desfazer),
            CTRL_C | CTRL_X => {
                let s = self.est.borrow().busca.selecionado().to_string();
                if !s.is_empty() && doca_busca::copiar(&s).is_ok() && unidade == CTRL_X {
                    self.est.borrow_mut().editar(|b| b.apagar(false, false));
                }
            }
            CTRL_V => {
                if let Some(s) = doca_busca::copiado() {
                    self.est.borrow_mut().editar(|b| b.colar(s, MAXIMO));
                }
            }
            APAGAR | APAGAR_PALAVRA => self.est.borrow_mut().editar(|b| b.apagar(false, unidade == APAGAR_PALAVRA)),
            _ => {
                // shortcut: letras fora do plano básico (emoji) não entram; nenhuma configuração tem uma no nome.
                if let Some(c) = char::from_u32(unidade.into()).filter(|c| !c.is_control()) {
                    self.est.borrow_mut().editar(|b| b.inserir(c.encode_utf8(&mut [0; 4]), MAXIMO));
                }
            }
        }
    }

    fn mensagem(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let ponto = || {
            let k = self.est.borrow().escala;
            (lp.0 as i16 as f32 / k - MARGEM, (lp.0 >> 16) as i16 as f32 / k - MARGEM)
        };
        match m {
            WM_CLOSE => self.fechar(),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                self.antes.take();
                if !self.discreto.get() {
                    self.fechar();
                }
            }
            _ if !self.aberto.get() => return None,
            WM_KEYDOWN => return self.tecla(VIRTUAL_KEY(wp.0 as u16)).then_some(LRESULT(0)),
            WM_CHAR => self.escrever(wp.0 as u16),
            WM_MOUSEWHEEL => self.est.borrow_mut().rolar(if (wp.0 >> 16) as i16 > 0 { -1 } else { 1 }),
            WM_MOUSEMOVE => {
                let (x, y) = ponto();
                self.mover(x, y);
            }
            WM_MOUSELEAVE => {
                let e = &mut *self.est.borrow_mut();
                if e.sob.take().is_some() {
                    let _ = e.pintar();
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ponto();
                self.descer(x, y);
            }
            WM_LBUTTONUP => {
                let (x, y) = ponto();
                self.subir(x, y);
            }
            WM_CAPTURECHANGED => {
                let e = &mut *self.est.borrow_mut();
                if e.apertado.take().is_some() && e.na_mao.take().is_some() {
                    let _ = e.pintar();
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn recebe(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Interno;
    if !p.is_null() {
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.mensagem(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}

#[cfg(test)]
mod testes {
    use super::*;

    const LADOS: [Lado; 4] = [Lado::Embaixo, Lado::Cima, Lado::Esquerda, Lado::Direita];

    fn todas() -> Vec<Qual> {
        (0..GRUPOS.len()).flat_map(|g| vistas(g, "")).collect()
    }

    #[test]
    fn tudo_tem_traducao() {
        let mut textos: Vec<&str> = CORES.iter().map(|c| c.1).collect();
        for (grupo, _, linhas) in GRUPOS {
            textos.push(grupo);
            for l in linhas {
                textos.extend([l.nome, l.palavras]);
                match l.tipo {
                    Tipo::Escolha(v) => textos.extend(v),
                    Tipo::Abre(nome, _) => textos.push(nome),
                    _ => {}
                }
            }
        }
        let faltam: Vec<_> = textos.iter().filter(|s| **s != "Doca" && !doca_idioma::falta(s).is_empty()).collect();
        assert!(faltam.is_empty(), "{faltam:#?}");
    }

    #[test]
    fn cada_valor_vai_e_volta() {
        for lado in LADOS {
            for q in todas() {
                let l = linha(q);
                for v in 0..l.quantos() {
                    // Em linhas diferentes: na mesma, o relógio só fica nas pontas.
                    let mut o = Opcoes { lado, relogio_linha: 1, ..Default::default() };
                    (l.por)(&mut o, v);
                    assert_eq!((l.ler)(&o), v, "{} {lado:?}", l.nome);
                }
            }
        }
    }

    #[test]
    fn cada_orientacao_lembra_o_seu_lugar() {
        let mut o = Opcoes { lado: Lado::Cima, coluna: -1, linha: 1, juncao: Juncao::Acima, ..Default::default() };
        let antes = o.lugar();
        o.orientar(true);
        assert_eq!((o.lado, o.coluna, o.linha, o.juncao), (Lado::Esquerda, 0, 0, Juncao::Nenhuma));
        por_no_ponto(&mut o, false, (4, 2));
        assert_eq!((o.lado, o.linha, ponto(&o, true)), (Lado::Direita, 0, (0, 4)), "a do relógio não sai da esquerda");
        o.orientar(false);
        assert_eq!(o.lugar(), antes);
        o.orientar(true);
        assert_eq!(o.lado, Lado::Direita);
    }

    #[test]
    fn na_miniatura_cada_ponto_e_o_seu() {
        let tela = rect(100.0, 50.0, 270.0, 152.0);
        for (em_pe, modo) in [false, true].into_iter().flat_map(|e| RECOLHER.map(|m| (e, m))) {
            for relogio in [false, true] {
                for i in 0..25 {
                    let mut o = Opcoes { icones: modo, relogio: modo, ..Default::default() };
                    o.orientar(em_pe);
                    // A outra num canto em que não atrapalha este ponto.
                    let quer = (i % 5, i / 5);
                    let longe = if em_pe { ((quer.0 + 2) % 5, 2) } else { (2, (quer.1 + 2) % 5) };
                    por_no_ponto(&mut o, !relogio, longe);
                    let mut n = o;
                    por_no_ponto(&mut n, relogio, quer);
                    assert_eq!(ponto(&n, relogio), quer, "{em_pe} {relogio}");
                    let barras = mini(&n, tela);
                    assert!(barras.iter().all(|r| r.x >= tela.x && r.right() <= tela.right() && r.y >= tela.y && r.bottom() <= tela.bottom()), "{barras:?}");
                    // Solta no meio de onde ela está, fica nela.
                    let de_volta = solta_na_mini(&n, tela, relogio, barras[relogio as usize].center_point());
                    assert_eq!(ponto(&de_volta, relogio), quer, "{em_pe} {relogio}");
                    assert_eq!(de_volta.juncao, Juncao::Nenhuma);
                }
            }
        }
    }

    #[test]
    fn na_miniatura_gruda_do_lado_que_se_ve() {
        let tela = rect(0.0, 0.0, 270.0, 152.0);
        for lado in LADOS {
            let o = Opcoes { lado, linha: 1, relogio_linha: 4, ..Default::default() };
            let i = mini(&o, tela)[0];
            for (vista, (x, y)) in [(1, (i.cx(), i.y - 5.0)), (2, (i.cx(), i.bottom() + 5.0)), (3, (i.x - 5.0, i.cy())), (4, (i.right() + 5.0, i.cy()))] {
                let n = solta_na_mini(&o, tela, true, (x, y));
                assert_eq!(juncao_na_tela(lado, n.juncao), vista, "{lado:?}");
                let [icones, relogio] = mini(&n, tela);
                assert_eq!(conta::lado(icones, relogio, 1.0, None), Some(JUNCOES[vista]));
            }
        }
    }

    #[test]
    fn busca_acha_por_nome_opcao_e_sinonimo() {
        let nomes = |b: &str| vistas(0, b).into_iter().map(|q| linha(q).nome).collect::<Vec<_>>();
        assert_eq!(nomes("opacidade"), ["Vidro"]);
        assert_eq!(nomes("orientacao"), ["Orientação"]);
        assert_eq!(nomes("escuro"), ["Tema"]);
        assert_eq!(nomes("juntar"), ["Juntar o relógio"]);
        assert!(nomes("xyz").is_empty() && nomes("esconder").len() == 2 && nomes(" ").len() == GRUPOS[0].2.len());
    }

    #[test]
    fn linhas_cabem_e_cada_uma_responde_no_seu_ponto() {
        assert!(area(CABEM - 1).bottom() <= ALTURA);
        let mut e = Estado {
            escala: 1.0,
            o: Opcoes::default(),
            atualizacao: Atualizacao::default(),
            amb: None,
            p: Palette::new(true, Color::WHITE, 0.7),
            camada: None,
            _estilo: None,
            _vidro: None,
            sob: None,
            apertado: None,
            maximo: *TAMANHOS.end(),
            do_relogio: false,
            na_mao: None,
            pega: (0.0, 0.0),
            certeza: false,
            grupo: 0,
            busca: Edicao::default(),
            sobra: Cell::new(0.0),
            cursor: None,
            rol: 0,
            foco: None,
        };
        for g in 0..GRUPOS.len() {
            e.grupo = g;
            assert_eq!(e.lugares(0).len(), e.vistas().len(), "um grupo não precisa rolar");
            for (q, a) in e.lugares(0) {
                if let Tipo::Sobre = linha(q).tipo {
                    continue;
                }
                let c = linha(q).controle(a);
                assert!(c.y >= a.y && c.bottom() <= a.bottom() && c.x > a.x && c.right() <= a.right());
                assert!(matches!(e.em(c.x + 3.0, c.cy()), Some(Alvo::Valor(v, _) | Alvo::Mapa(v)) if v == q), "{q:?}");
            }
            let a = area_do_grupo(g);
            assert_eq!(e.em(a.cx(), a.cy()), Some(Alvo::Grupo(g)));
        }
        assert_eq!(e.em(RESTAURA.cx(), RESTAURA.cy()), Some(Alvo::Restaurar));
        let lupa = GRUPOS[0].2.last().unwrap();
        assert_eq!((lupa.no_trilho(-50.0), lupa.no_trilho(999.0)), (0, 9));
        assert_eq!((e.em(X.cx(), X.cy()), e.em(BUSCA.cx(), BUSCA.cy())), (Some(Alvo::Fechar), Some(Alvo::Busca)));
    }
}
