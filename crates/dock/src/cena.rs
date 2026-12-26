//! Tudo o que se vê: as ilhas, os ícones e a etiqueta. Medidas em pixels físicos, com origem no canto
//! das janelas. Aqui só se dá destino às coisas; quem move é o compositor.
use crate::conta;
use crate::lado;
use crate::papel;
use crate::pintura::{self, Canto, Parte};
use crate::previa::Previa;
use crate::vidro::Vidro;
use doca_tipos::{Aparencia, Cantos, Cor, ItemDock, Juncao, Lado, Marca, Opcoes, Recolher, Vidro as Jeito, Zoom};
use smooth_compose::glass::{fade, go, scale, ui_color};
use smooth_compose::parts::{glide, Frame};
use smooth_compose::play::hop;
use smooth_compose::{Align, Backdrop, Gfx, GlassStyle, Layer, TextStyle};
use smooth_motion::{Motion, Spring};
use smooth_shapes::color::{accent_bgra, rgb, Color, Palette};
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub const LANCADOR: &str = "\u{1}lancador";
const TRACO: &str = "\u{1}traco";

/// `None` quando não há cor, ou quando ela depende da capa da música.
pub fn tom(c: Cor) -> Option<Color> {
    Some(match c {
        Cor::Nenhuma | Cor::Capa => return None,
        Cor::Azul => rgb(0x2f7bff),
        Cor::Roxo => rgb(0x8a4dff),
        Cor::Rosa => rgb(0xff4f9a),
        Cor::Vermelho => rgb(0xf0383f),
        Cor::Laranja => rgb(0xff8a1f),
        Cor::Verde => rgb(0x1fb866),
    })
}

/// O que muda quando muda o monitor ou o tema.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ambiente {
    /// Do monitor, em coordenadas da tela.
    pub x: i32,
    pub fundo: i32,
    pub largura: i32,
    pub altura: i32,
    pub escala: f32,
    pub escuro: bool,
    pub transparente: bool,
    pub destaque: Color,
    pub calmo: bool,
    /// Quanto a dock está acima do lugar normal, em pixels.
    pub sobe: i32,
    pub jeito: Aparencia,
    /// Em pé, o monitor acima é visto virado: `largura` é o comprimento do lado.
    pub lado: Lado,
    /// O monitor de verdade, na tela: x, y, largura e altura.
    pub tela: (i32, i32, i32, i32),
}

impl Ambiente {
    pub fn em_pe(&self) -> bool {
        self.lado.em_pe()
    }
    /// O mesmo monitor para uma janelinha, que nunca fica virada.
    pub fn deitado(self) -> Ambiente {
        let (x, y, largura, altura) = self.tela;
        Ambiente { x, fundo: y + altura, largura, altura, lado: Lado::Embaixo, ..self }
    }
    /// Em pé, a prévia e a etiqueta pedem mais espaço para longe da borda.
    fn medidas(&self) -> Medidas {
        Medidas::novas(self.largura, self.escala, self.cresce(), self.em_pe())
    }
    /// O topo das janelas da dock, com `folga` pixels livres embaixo delas.
    pub fn topo(&self, folga: i32, m: &Medidas) -> i32 {
        self.fundo - self.sobe - folga - m.altura as i32
    }
    /// Quanto a onda abre os ícones.
    fn lupa(&self) -> f32 {
        if self.jeito.zoom == Zoom::Onda {
            self.cresce()
        } else {
            0.0
        }
    }
    /// Quanto cresce o ícone apontado. Sozinho, só até o vão entre ele e os vizinhos.
    fn cresce(&self) -> f32 {
        let toda = f32::from(self.jeito.lupa.min(90)) / 100.0;
        if self.jeito.zoom == Zoom::Onda {
            toda
        } else {
            toda * 0.4
        }
    }
    /// O raio de um canto de `r` pixels lógicos numa placa com `alta` de altura.
    pub fn canto(&self, r: f32, alta: f32) -> f32 {
        let k = match self.jeito.cantos {
            Cantos::Retos => 0.3,
            Cantos::Normais => 1.0,
            Cantos::Redondos => 1.6,
        };
        ((r * k).min(alta / 2.0) * self.escala).round()
    }
    /// As cores, com `mais` de corpo no vidro além do escolhido.
    pub(crate) fn cores(&self, mais: f32, capa: Option<Color>) -> Palette {
        let forca = match self.jeito.vidro {
            Jeito::Transparente => 0.3,
            Jeito::Normal => 0.44,
            Jeito::Fosco => 0.82,
        } + if self.escuro { 0.02 } else { -0.02 };
        let mut p = Palette::new(self.escuro, self.destaque, forca + mais);
        let qual = if self.jeito.cor == Cor::Capa { capa } else { tom(self.jeito.cor) };
        let Some(cor) = qual else { return p };
        // Pouco no claro e só até o meio no escuro, para o texto continuar legível.
        let tinge = |c: Color| c.mix(cor.alpha(c.a), if self.escuro { 0.42 } else { 0.28 });
        p.tint = (tinge(p.tint.0), tinge(p.tint.1));
        p
    }
    /// Quanto a barra dos ícones sobe até encostar na borda oposta, com a mesma folga.
    pub fn cheio(&self) -> i32 {
        let m = self.medidas();
        (self.altura - (2.0 * m.folga + m.ilha) as i32).max(0)
    }
    /// O mesmo para a do relógio, mais fina. Em pé, ela segue o eixo dos ícones, e a conta é a deles.
    pub fn cheio_do_relogio(&self) -> i32 {
        let m = self.medidas();
        if self.em_pe() {
            self.cheio()
        } else {
            self.cheio() + (m.ilha - pintura::ALTURA_STATUS * self.escala) as i32
        }
    }
    /// A altura da barra do relógio: na linha dos ícones, a deles.
    pub fn sobe_do_relogio(&self, o: &Opcoes) -> i32 {
        conta::linha(o.relogio_linha, if o.linha == o.relogio_linha { self.cheio() } else { self.cheio_do_relogio() })
    }
}

/// Medidas em pixels físicos, inteiros para as bordas saírem nítidas.
#[derive(Clone, Copy)]
pub struct Medidas {
    pub largura: f32,
    pub altura: f32,
    pub folga: f32,
    pub ilha: f32,
    icone: f32,
    celula: f32,
    traco: f32,
    pub recuo: f32,
    /// O espaço de pegar a dock, antes do primeiro ícone.
    pega: f32,
    /// Lado em que os ícones são pintados: o do ícone mais crescido.
    maior: f32,
    /// Onde os ícones pisam.
    chao: f32,
    /// Fundo das ilhas.
    pub fundo: f32,
}

impl Medidas {
    /// `lupa` é quanto o ícone sob o ponteiro cresce.
    pub fn novas(largura: i32, k: f32, lupa: f32, em_pe: bool) -> Medidas {
        let q = |v: f32| (v * k).round();
        // Cabe a prévia das janelas, com a sombra.
        let altura = q(if em_pe { 420.0 } else { 330.0 });
        let folga = q(11.0);
        let fundo = altura - folga;
        Medidas {
            largura: largura as f32,
            altura,
            folga,
            ilha: q(70.0),
            icone: q(48.0),
            celula: q(48.0) + q(8.0),
            traco: q(18.0),
            recuo: q(6.0),
            pega: q(12.0),
            maior: q(48.0 * (1.0 + lupa)),
            // Em pé não há chão: os ícones ficam no meio do vidro.
            chao: fundo - q(if em_pe { 11.0 } else { 13.0 }),
            fundo,
        }
    }
    /// Quanto falta para um ícone, no chão, ficar no meio do vidro: sem os pontinhos de aberto, o chão não precisa ser alto.
    fn ate_o_meio(&self, cabe: f32) -> f32 {
        (self.fundo - self.ilha / 2.0 - (self.chao - (self.icone * cabe).round() / 2.0)).round()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tipo {
    Lancador,
    App,
    Traco,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Onde {
    Coluna(i8),
    Solta(f32),
}

pub struct Elem {
    pub chave: String,
    pub tipo: Tipo,
    props: CompositionPropertySet,
    casa: ContainerVisual,
    dentro: ContainerVisual,
    /// Dentro dele, o que tem de ficar de pé com a dock virada.
    pe: ContainerVisual,
    camada: Option<Layer>,
    /// A contagem, o selo e o progresso, só enquanto há algum.
    marca: Option<Layer>,
    ponto: Option<SpriteVisual>,
    /// A silhueta em preto, que escurece o ícone apertado.
    escuro: Option<SpriteVisual>,
    /// Para onde vão, em repouso.
    c: f32,
    w: f32,
    saindo: Option<Instant>,
}

pub struct Cena {
    gfx: Rc<Gfx>,
    pub m: Medidas,
    pub amb: Ambiente,
    pub mov: Motion,
    p: Palette,
    /// Cor predominante da capa da música que está tocando.
    cor_capa: Option<Color>,
    /// Vira tudo quando a dock fica em pé.
    pub tela: ContainerVisual,
    /// Onde a barra na mão vai parar se for solta.
    fantasma: Frame,
    /// Desliza para fora da tela com tudo dentro.
    pub palco: ContainerVisual,
    /// O que as fórmulas chamam de `l`: a lente (x, k, r), a ilha (a, b), quanto ela está para o lado (dx),
    /// o topo da dock no monitor (t), o da barra do relógio (u) e a escala enquanto muda de tamanho (s).
    lente: CompositionPropertySet,
    /// O papel de parede borrado, que não muda quando só a dock muda.
    pub papel: Option<CompositionBrush>,
    /// A dos ícones e a do relógio, que saem da tela cada uma por si.
    barras: [ContainerVisual; 2],
    icones: ContainerVisual,
    pontos: ContainerVisual,
    marca: Layer,
    ilha: Vidro,
    direita: Vidro,
    centro: ContainerVisual,
    camada_status: Layer,
    realce: Frame,
    _pega: [Layer; 2],
    /// Os pontinhos da do relógio, que somem quando ela está recolhida e grudada: aí se leva pelos dos ícones.
    pega_relogio: ContainerVisual,
    margem: f32,
    /// O traço entre as duas quando estão juntas.
    divisa: SpriteVisual,
    etiqueta: Vidro,
    camada_etiqueta: Layer,
    pe_etiqueta: ContainerVisual,
    /// Do texto dela, em pixels.
    larga_dica: f32,
    /// Quanto o conteúdo da barra do relógio está para o lado: recolhida, só a hora fica na janelinha dela.
    corre: f32,
    sobra: f32,
    pub previa: Previa,
    _estilos: [GlassStyle; 2],
    pub elems: Vec<Elem>,
    /// Bordas da ilha central em repouso.
    a: f32,
    b: f32,
    /// Quanto os ícones encolheram para caber; 1 é o normal.
    cabe: f32,
    /// Só o primeiro ícone à vista.
    pub compacta: bool,
    /// Quanto os ícones descem para ficar no meio do vidro.
    desce: f32,
    pub partes: Vec<(Parte, Rect)>,
    pub ret_status: Rect,
    /// Da ilha da direita só a hora está à vista.
    pub so_a_hora: bool,
    /// A largura dela aberta, em pixels lógicos, sem arredondar.
    relogio_logico: f32,
    /// O lugar dela quando está aberta.
    pub inteira: Rect,
    /// O ponto da barra do relógio, e quanto ela está acima do lugar normal.
    pub onde_relogio: Onde,
    pub sobe_relogio: i32,
    /// As duas barras estão na mesma linha, e a dos ícones desvia.
    pub juntas: bool,
    /// O que a dos ícones deixa livre à esquerda e à direita.
    reserva: (f32, f32),
    topo_relogio: f32,
    /// As duas são uma só, com o relógio deste lado.
    pub juncao: Juncao,
    /// Onde ele grudaria se fosse solto agora.
    pub perto: Option<Juncao>,
    /// O `x`, o `m` e o `n` da placa do relógio, e os números da placa dos ícones, para só animar o que muda.
    preso: (f32, f32, f32),
    placa: [f32; 6],
    /// O meio da tela para a ilha dos ícones, contando o que o relógio toma de um dos lados.
    pub normal: f32,
    /// O ponto em que a ilha fica, ou o meio dela enquanto está na mão ou a caminho de um.
    pub onde: Onde,
    /// O meio da ilha: agora, e o menor e o maior que cabem na tela.
    pub centro_da_ilha: f32,
    pub limites: (f32, f32),
    /// Metade da largura da ilha: a de agora, e a dela recolhida ao primeiro ícone.
    metade: f32,
    metade_recolhida: f32,
    /// A ilha vive recolhida, então os pontos da tela são os do primeiro ícone.
    pub so_o_primeiro: bool,
    pub sobre: bool,
    /// O ponteiro acabou de sair, e a lente ainda está encolhendo onde ele estava.
    saiu: Option<Instant>,
    /// Onde o ponteiro pôs a lente.
    olho: f32,
    /// O ícone que cresceu sozinho.
    foco: Option<String>,
    /// Quando os ícones começaram a sair de trás do primeiro.
    abriu: Option<Instant>,
    /// O ícone na mão, que `arruma` não leva para o lugar.
    pub solto: Option<String>,
    /// Quanto a ilha está à direita do meio do monitor.
    dx: f32,
    /// As duas partes de `dx`: o ponto para onde ela vai com mola, e o que a mão andou desde lá.
    ponto: f32,
    mao: f32,
    topo: f32,
    /// Quanto a cena está esticada.
    s: f32,
    dica: Option<(String, f32)>,
}

/// Preenche os quadros entre um aviso do mouse e outro, sem atraso que se note.
pub const SEGUE: Spring = Spring::new(110.0, 1.0);
/// Quanto a lente leva para sumir depois que o ponteiro sai.
const ENCOLHE: Duration = Duration::from_millis(350);
/// O que os ícones levam para quase chegar ao lugar quando a barra se abre.
const ABRE: Duration = Duration::from_millis(150);
const FAXINA: Duration = Duration::from_millis(500);

fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

impl Cena {
    /// `papel` é o da cena anterior, se o papel de parede e o monitor são os mesmos.
    pub fn nova(gfx: &Rc<Gfx>, amb: Ambiente, papel: Option<CompositionBrush>) -> Result<Cena> {
        let c = &gfx.compositor;
        let k = amb.escala;
        let m = amb.medidas();
        let area = (m.largura, m.altura);
        let mov = Motion { reduced: amb.calmo, ..Default::default() };
        let p = amb.cores(0.0, None);

        let lente = c.CreatePropertySet()?;
        for (n, v) in [
            (h!("x"), 0.0),
            (h!("o"), 0.0),
            (h!("q"), 0.0),
            (h!("k"), 0.0),
            (h!("r"), conta::ALCANCE * m.celula),
            (h!("a"), m.largura / 2.0),
            (h!("b"), m.largura / 2.0),
            (h!("i"), 0.0),
            (h!("j"), 0.0),
            (h!("z"), m.icone),
            (h!("dx"), 0.0),
            (h!("dp"), 0.0),
            (h!("dm"), 0.0),
            (h!("t"), 0.0),
            (h!("u"), 0.0),
            (h!("v"), 0.0),
            (h!("cm"), 0.0),
            (h!("cx"), 0.0),
            (h!("cy"), m.altura),
            (h!("s"), 1.0),
            (h!("dy"), 0.0),
        ] {
            lente.InsertScalar(n, v)?;
        }
        for (n, u) in [(h!("i"), "l.a"), (h!("j"), "l.b")] {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(conta::formula(u)))?;
            e.SetReferenceParameter(h!("l"), &lente)?;
            lente.StartAnimation(n, &e)?;
        }
        for (n, u) in [(h!("dx"), h!("l.dp + l.dm")), (h!("x"), h!("l.o + l.q"))] {
            let e = c.CreateExpressionAnimationWithExpression(u)?;
            e.SetReferenceParameter(h!("l"), &lente)?;
            lente.StartAnimation(n, &e)?;
        }
        // shortcut: em pé sem as transparências do Windows o vidro é liso; o papel de parede teria de ser virado também.
        let papel = if amb.transparente || amb.lado != Lado::Embaixo { None } else { papel.or_else(|| papel::borrado(gfx, m.largura, amb.altura as f32).and_then(|l| l.brush().cast()).ok()) };
        let fundo = || match &papel {
            _ if amb.transparente => Backdrop::Live,
            Some(b) => Backdrop::Wallpaper(b.clone()),
            None => Backdrop::Solid,
        };
        let forca = if amb.escuro { 0.85 } else { 0.5 };
        // A sombra da etiqueta é menor: ela tem a altura de uma linha.
        let estilos = [GlassStyle::new(gfx, fundo(), k, forca)?, GlassStyle::new(gfx, fundo(), k * 0.4, forca)?];
        let tela = amb.altura as f32;
        // Com o relógio grudado, a placa dos ícones é a das duas: `e` e `d` são o que ele toma dos lados, e `p`, a
        // largura dele quando está acima ou abaixo. Acima (`v`), ele sobe com o ícone que cresce.
        let placa = ["((l.i + l.j - Max(l.j - l.i, g.p)) / 2 - g.e)", "(g.y - l.v * l.k * l.z)", "(Max(l.j - l.i, g.p) + g.e + g.d)", "(g.h + l.v * l.k * l.z)"];
        let ilha = Vidro::novo(gfx, area, tela, "l.dx", "l.t", placa, &lente, &estilos[0], &p)?;
        let direita = Vidro::novo(gfx, area, tela, "0", "(l.u - l.v * l.k * l.z)", ["(g.x + g.m * (l.dx + l.i * (1 - g.n) + l.j * g.n))", "g.y", "g.w", "g.h"], &lente, &estilos[0], &p)?;
        let forte = amb.cores(0.2, None);
        let folga = m.folga;
        let meio = format!("Clamp({} + l.dx * g.x - g.w / 2, {folga}, {} - {folga} - g.w)", conta::formula("g.c"), m.largura);
        let etiqueta = Vidro::novo(gfx, area, tela, "0", "l.t", [&meio, "g.y", "g.w", "g.h"], &lente, &estilos[1], &forte)?;
        let previa = Previa::nova(gfx, &m, &amb, &lente, &estilos[0], forte)?;
        for (v, n, x) in [
            (&ilha, h!("y"), m.fundo - m.ilha),
            (&ilha, h!("h"), m.ilha),
            (&ilha, h!("r"), amb.canto(22.0, 70.0)),
            (&direita, h!("y"), m.fundo - (pintura::ALTURA_STATUS * k).round()),
            (&direita, h!("h"), (pintura::ALTURA_STATUS * k).round()),
            (&direita, h!("r"), amb.canto(17.0, pintura::ALTURA_STATUS)),
            (&etiqueta, h!("h"), (28.0 * k).round()),
            (&etiqueta, h!("r"), amb.canto(9.0, 28.0)),
        ] {
            v.props.InsertScalar(n, x)?;
        }
        etiqueta.raiz.SetOpacity(0.0)?;

        let marca = gfx.layer()?;
        let d = (5.0 * k).round();
        marca.paint(d, d, 1.0, |q| q.circle(d / 2.0, d / 2.0, d / 2.0, p.text))?;

        let pega = gfx.layer()?;
        let (w, h) = (m.pega, (18.0 * k).round());
        pega.paint(w / k, h / k, k, |q| pintura::pega(q, q.area(), false, &p))?;
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3({}, {}, 0)", conta::formula(&format!("(l.a + {})", m.recuo)), (m.fundo - (m.ilha + h) / 2.0).round())))?;
        e.SetReferenceParameter(h!("l"), &lente)?;
        pega.visual.StartAnimation(h!("Offset"), &e)?;

        let realce = Frame::new(gfx, (m.largura, m.ilha), 0.0, p.text.alpha(0.10))?;
        let (camada_status, camada_etiqueta) = (gfx.layer()?, gfx.layer()?);
        // Pintada sempre inteira: recolher e abrir só a corre atrás da placa, sem repintar nem piscar.
        let (correm, pe_status, pe_etiqueta) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        pe_status.SetTransformMatrix(lado::desvira(amb.lado, (pintura::ALTURA_STATUS * k).round()))?;
        pe_status.Children()?.InsertAtTop(&camada_status.visual)?;
        correm.Children()?.InsertAtTop(&pe_status)?;
        // Os pontinhos ficam parados na ponta, e o que corre some antes de chegar neles.
        let (h, pega_w) = ((pintura::ALTURA_STATUS * k).round(), (pintura::ATE_A_PEGA * k).round());
        let (recorte, pe_pega, pega_relogio) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, gfx.layer()?);
        recorte.SetClip(&c.CreateInsetClip()?)?;
        recorte.Children()?.InsertAtTop(&correm)?;
        let onde = lado::para_tela(amb.lado, h / k, rect(pintura::ATE_A_PEGA - 14.0, 0.0, 14.0, h / k));
        let (lw, lh) = if amb.em_pe() { (h / k, pega_w / k) } else { (pega_w / k, h / k) };
        pega_relogio.paint(lw, lh, k, |q| pintura::pega(q, onde, amb.em_pe(), &p))?;
        pe_pega.SetTransformMatrix(lado::desvira(amb.lado, h))?;
        pe_pega.Children()?.InsertAtTop(&pega_relogio.visual)?;
        for v in [&realce.visual.cast::<Visual>()?, &recorte.cast()?, &pe_pega.cast()?] {
            direita.janela.Children()?.InsertAtTop(v)?;
        }
        for (v, n, f) in [(&correm, h!("Offset"), "Vector3(g.o - g.i, 0, 0)"), (&recorte, h!("Offset"), "Vector3(g.i, 0, 0)"), (&recorte, h!("Size"), "Vector2(Max(g.w - g.i - g.f, 0), g.h)")] {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
            e.SetReferenceParameter(h!("g"), &direita.props)?;
            v.StartAnimation(n, &e)?;
        }
        direita.props.InsertScalar(h!("i"), pega_w)?;
        let divisa = c.CreateSpriteVisual()?;
        divisa.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.text.alpha(0.20)))?)?;
        divisa.SetOpacity(0.0)?;
        direita.conteudo.Children()?.InsertAtTop(&divisa)?;
        pe_etiqueta.Children()?.InsertAtTop(&camada_etiqueta.visual)?;
        etiqueta.conteudo.Children()?.InsertAtTop(&pe_etiqueta)?;

        let palco = c.CreateContainerVisual()?;
        let vira = c.CreateContainerVisual()?;
        vira.SetTransformMatrix(lado::vira(amb.lado, amb.altura as f32))?;
        vira.Children()?.InsertAtTop(&palco)?;
        let fantasma = Frame::new(gfx, (m.largura, amb.altura as f32), 0.0, p.accent.alpha(0.28))?;
        palco.Children()?.InsertAtBottom(&fantasma.visual)?;
        let (icones, pontos) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        // A prévia vai por baixo para a sombra dela não escurecer os ícones.
        let (centro, canto) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        for v in [&ilha.raiz.cast::<Visual>()?, &pega.visual.cast()?, &pontos.cast()?, &icones.cast()?] {
            centro.Children()?.InsertAtTop(v)?;
        }
        canto.Children()?.InsertAtTop(&direita.raiz)?;
        // O palco desliza para fora da tela; este leva tudo à altura escolhida.
        let altura = c.CreateContainerVisual()?;
        palco.Children()?.InsertAtTop(&altura)?;
        let barras = [c.CreateContainerVisual()?, c.CreateContainerVisual()?];
        barras[0].Children()?.InsertAtTop(&centro)?;
        barras[1].Children()?.InsertAtTop(&canto)?;
        let altura_relogio = c.CreateContainerVisual()?;
        // Entre a placa dos ícones, que pode ser a dela também, e a etiqueta.
        let altura_etiqueta = c.CreateContainerVisual()?;
        palco.Children()?.InsertAtTop(&altura_relogio)?;
        palco.Children()?.InsertAtTop(&altura_etiqueta)?;
        altura_etiqueta.Children()?.InsertAtTop(&etiqueta.raiz)?;
        altura_relogio.Children()?.InsertAtTop(&barras[1])?;
        for v in [previa.raiz(), &barras[0]] {
            altura.Children()?.InsertAtTop(v)?;
        }
        // Mudando de tamanho, cada ilha cresce a partir da borda em que está; refeita, fica no mesmo lugar.
        centro.SetCenterPoint(v3(m.largura / 2.0, m.altura))?;
        // Presa, a barra do relógio cresce em torno do mesmo ponto que a dos ícones, também enquanto ele anda.
        let ponto_do_canto = format!("Vector3(l.cm * ({} + l.dx) + l.cx, l.cy, 0)", m.largura / 2.0);
        for (v, n, f) in [
            (&canto, h!("CenterPoint"), ponto_do_canto.as_str()),
            (&altura, h!("Offset"), "Vector3(0, l.t, 0)"),
            (&altura_etiqueta, h!("Offset"), "Vector3(0, l.t, 0)"),
            (&altura_relogio, h!("Offset"), "Vector3(0, l.u - l.v * l.k * l.z, 0)"),
            (&centro, h!("Offset"), "Vector3(l.dx, 0, 0)"),
            (&icones, h!("Offset"), "Vector3(0, l.dy, 0)"),
            (&centro, h!("Scale"), "Vector3(l.s, l.s, 1)"),
            (&canto, h!("Scale"), "Vector3(l.s, l.s, 1)"),
        ] {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
            e.SetReferenceParameter(h!("l"), &lente)?;
            v.StartAnimation(n, &e)?;
        }
        Ok(Cena {
            gfx: gfx.clone(),
            m,
            amb,
            mov,
            p,
            cor_capa: None,
            tela: vira,
            fantasma,
            palco,
            lente,
            papel,
            barras,
            icones,
            pontos,
            marca,
            ilha,
            direita,
            centro,
            camada_status,
            realce,
            _pega: [pega, pega_relogio],
            pega_relogio: pe_pega,
            margem: pega_w,
            divisa,
            etiqueta,
            camada_etiqueta,
            pe_etiqueta,
            larga_dica: 0.0,
            corre: 0.0,
            sobra: 0.0,
            previa,
            _estilos: estilos,
            elems: vec![],
            a: m.largura / 2.0,
            b: m.largura / 2.0,
            cabe: 1.0,
            compacta: false,
            desce: 0.0,
            partes: vec![],
            ret_status: Rect::default(),
            so_a_hora: false,
            relogio_logico: 0.0,
            inteira: Rect::default(),
            onde_relogio: Onde::Coluna(2),
            sobe_relogio: 0,
            juntas: true,
            reserva: (m.folga, m.folga),
            topo_relogio: 0.0,
            juncao: Juncao::Nenhuma,
            perto: None,
            preso: (0.0, 0.0, 0.0),
            placa: [0.0; 6],
            normal: m.largura / 2.0,
            onde: Onde::Coluna(0),
            centro_da_ilha: m.largura / 2.0,
            limites: (m.largura / 2.0, m.largura / 2.0),
            metade: 0.0,
            metade_recolhida: 0.0,
            so_o_primeiro: false,
            sobre: false,
            saiu: None,
            olho: 0.0,
            foco: None,
            abriu: None,
            solto: None,
            dx: 0.0,
            ponto: 0.0,
            mao: 0.0,
            topo: 0.0,
            s: 1.0,
            dica: None,
        })
    }

    fn elem(&self, chave: &str, tipo: Tipo, c0: f32) -> Result<Elem> {
        let c = &self.gfx.compositor;
        let m = &self.m;
        let props = c.CreatePropertySet()?;
        for (n, v) in [(h!("c"), c0), (h!("w"), 0.0), (h!("i"), 0.0), (h!("j"), 0.0), (h!("z"), 0.0)] {
            props.InsertScalar(n, v)?;
        }
        let liga = |o: &CompositionObject, nome: &HSTRING, f: &str| -> Result<()> {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
            e.SetReferenceParameter(h!("e"), &props)?;
            e.SetReferenceParameter(h!("l"), &self.lente)?;
            o.StartAnimation(nome, &e)
        };
        for (n, u) in [(h!("i"), "(e.c - e.w / 2)"), (h!("j"), "(e.c + e.w / 2)")] {
            liga(&props.cast()?, n, &conta::formula(u))?;
        }
        let (casa, dentro) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        casa.Children()?.InsertAtTop(&dentro)?;
        let pe = c.CreateContainerVisual()?;
        pe.SetTransformMatrix(lado::desvira(self.amb.lado, m.maior))?;
        dentro.Children()?.InsertAtTop(&pe)?;
        let mut feito = Elem {
            chave: chave.into(),
            tipo,
            props: props.clone(),
            casa: casa.clone(),
            dentro: dentro.clone(),
            pe: pe.clone(),
            camada: None,
            marca: None,
            ponto: None,
            escuro: None,
            c: c0,
            w: 0.0,
            saindo: None,
        };
        if tipo == Tipo::Traco {
            let (w, h) = ((1.0 * self.amb.escala).round(), (34.0 * self.amb.escala).round());
            let v = c.CreateSpriteVisual()?;
            v.SetSize(Vector2 { X: w, Y: h })?;
            v.SetBrush(&c.CreateColorBrushWithColor(ui_color(self.p.text.alpha(0.20)))?)?;
            dentro.Children()?.InsertAtTop(&v)?;
            liga(&casa.cast()?, h!("Offset"), &format!("Vector3((e.i + e.j) / 2 - {}, {} - l.z / 2, 0)", (w / 2.0).floor(), m.chao - (h / 2.0).round()))?;
            casa.SetCenterPoint(v3(0.0, h / 2.0))?;
            liga(&casa.cast()?, h!("Scale"), &format!("Vector3(1, l.z / {} * Min((e.j - e.i) / {}, 1), 1)", m.icone, m.traco * 0.8))?;
        } else {
            let s = m.maior;
            for v in [&casa, &dentro] {
                v.SetSize(Vector2 { X: s, Y: s })?;
                v.SetCenterPoint(v3(s / 2.0, s))?;
            }
            liga(&casa.cast()?, h!("Offset"), &format!("Vector3((e.i + e.j) / 2 - {}, {}, 0)", s / 2.0, m.chao - s))?;
            let f = m.icone / m.celula / s;
            liga(&casa.cast()?, h!("Scale"), &format!("Vector3((e.j - e.i) * {f} * (1 + e.z), (e.j - e.i) * {f} * (1 + e.z), 1)"))?;
            let l = self.gfx.layer()?;
            pe.Children()?.InsertAtTop(&l.visual)?;
            let preto = c.CreateMaskBrush()?;
            preto.SetMask(l.brush())?;
            preto.SetSource(&c.CreateColorBrushWithColor(ui_color(Color::BLACK.alpha(0.34)))?)?;
            let v = c.CreateSpriteVisual()?;
            v.SetSize(Vector2 { X: s, Y: s })?;
            v.SetBrush(&preto)?;
            v.SetOpacity(0.0)?;
            pe.Children()?.InsertAtTop(&v)?;
            feito.escuro = Some(v);
            let d = (5.0 * self.amb.escala).round();
            let v = c.CreateSpriteVisual()?;
            v.SetSize(Vector2 { X: d, Y: d })?;
            v.SetCenterPoint(v3(d / 2.0, d / 2.0))?;
            v.SetBrush(self.marca.brush())?;
            v.SetOpacity(0.0)?;
            liga(&v.cast()?, h!("Offset"), &format!("Vector3((e.i + e.j) / 2 - {}, {}, 0)", d / 2.0, (m.fundo - 6.5 * self.amb.escala - d / 2.0).round()))?;
            self.pontos.Children()?.InsertAtTop(&v)?;
            feito.camada = Some(l);
            feito.ponto = Some(v);
        }
        self.icones.Children()?.InsertAtTop(&casa)?;
        Ok(feito)
    }

    /// Leva a ilha à lista nova. `antes` é a lista que está na tela.
    pub fn itens(&mut self, antes: &[ItemDock], itens: &[ItemDock], anima: bool) -> Result<()> {
        let mut quer: Vec<(&str, Tipo, Option<&ItemDock>)> = vec![(LANCADOR, Tipo::Lancador, None)];
        for (i, it) in itens.iter().enumerate() {
            if !it.fixado && itens[..i].iter().all(|a| a.fixado) {
                quer.push((TRACO, Tipo::Traco, None));
            }
            quer.push((&it.app.id, Tipo::App, Some(it)));
        }
        let ordem: Vec<String> = self.elems.iter().map(|e| e.chave.clone()).collect();
        let mut velhos = std::mem::take(&mut self.elems);
        let mut novos: Vec<Elem> = Vec::with_capacity(quer.len());
        for (chave, tipo, item) in quer {
            let e = match velhos.iter().position(|e| e.chave == chave) {
                Some(i) => {
                    let mut e = velhos.remove(i);
                    if e.saindo.take().is_some() {
                        fade(&e.casa, None, 1.0, self.mov.content_in(), Duration::ZERO)?;
                    }
                    let era = antes.iter().find(|a| a.app.id == chave);
                    if let (Some(l), Some(it)) = (&e.camada, item) {
                        if !era.is_some_and(|a| a.app.nome == it.app.nome && mesmo_icone(a, it)) {
                            self.pinta(l, it)?;
                        }
                        if era.map(aceso) != Some(aceso(it)) {
                            self.acende(&e, aceso(it), anima)?;
                        }
                    }
                    if let Some(it) = item.filter(|it| era.is_none_or(|a| a.marca != it.marca)) {
                        self.pinta_marca(&mut e, &it.marca)?;
                    }
                    e
                }
                None => {
                    let c0 = novos.last().map_or(self.a + self.m.recuo + self.m.pega, |e| e.c + e.w / 2.0);
                    let mut e = self.elem(chave, tipo, c0)?;
                    match (&e.camada, item) {
                        (Some(l), Some(it)) => {
                            self.pinta(l, it)?;
                            self.acende(&e, aceso(it), anima)?;
                        }
                        (Some(l), None) => l.paint(self.m.maior, self.m.maior, 1.0, |q| pintura::lancador(q, self.amb.escuro))?,
                        _ => {}
                    }
                    if let Some(it) = item {
                        self.pinta_marca(&mut e, &it.marca)?;
                    }
                    if anima {
                        fade(&e.casa, Some(0.0), 1.0, self.mov.content_in(), Duration::ZERO)?;
                    }
                    e
                }
            };
            novos.push(e);
        }
        // Quem saiu fica no lugar, encolhendo, até a faxina.
        for mut e in velhos {
            let i = ordem.iter().position(|c| *c == e.chave).unwrap_or(0);
            let depois = ordem[..i].iter().rev().find_map(|c| novos.iter().position(|n| n.chave == *c)).map_or(0, |n| n + 1);
            if e.saindo.is_none() {
                e.saindo = Some(Instant::now() + FAXINA);
                fade(&e.casa, None, 0.0, self.mov.content_in(), Duration::ZERO)?;
                self.acende(&e, 0, true)?;
            }
            novos.insert(depois, e);
        }
        self.elems = novos;
        self.arruma(if anima { self.mov.panel() } else { None })
    }

    fn pinta(&self, l: &Layer, it: &ItemDock) -> Result<()> {
        l.paint(self.m.maior, self.m.maior, 1.0, |q| pintura::icone(q, &it.app, it.icone.as_deref(), self.amb.escuro))
    }

    fn pinta_marca(&self, e: &mut Elem, m: &Marca) -> Result<()> {
        if *m == Marca::default() {
            if let Some(l) = e.marca.take() {
                e.pe.Children()?.Remove(&l.visual)?;
            }
            return Ok(());
        }
        if e.marca.is_none() {
            let l = self.gfx.layer()?;
            e.pe.Children()?.InsertAtTop(&l.visual)?;
            e.marca = Some(l);
        }
        e.marca.as_ref().map_or(Ok(()), |l| l.paint(self.m.maior, self.m.maior, 1.0, |q| pintura::marca(q, m, &self.p)))
    }

    fn acende(&self, e: &Elem, estado: u8, anima: bool) -> Result<()> {
        let Some(v) = &e.ponto else { return Ok(()) };
        let t = if anima { self.mov.content_in() } else { Duration::ZERO };
        fade(v, None, [0.0, 0.6, 1.0][estado as usize], t, Duration::ZERO)?;
        scale(v, None, [0.2, 0.8, 1.0][estado as usize], if anima { self.mov.follow() } else { None }, Duration::ZERO)
    }

    /// Dá a cada um o seu lugar em repouso; só anima quem muda.
    pub fn arruma(&mut self, mola: Option<Spring>) -> Result<()> {
        let m = self.m;
        let fica = |e: &&Elem| e.saindo.is_none();
        let tracos = self.elems.iter().filter(fica).filter(|e| e.tipo == Tipo::Traco).count() as f32 * m.traco;
        let n = self.elems.iter().filter(fica).filter(|e| e.tipo != Tipo::Traco).count();
        let toma = match self.juncao {
            Juncao::Nenhuma => self.reserva.0 + self.reserva.1,
            Juncao::Acima | Juncao::Abaixo => 2.0 * m.folga,
            // Conta com ele aberto, ou os ícones mudariam de tamanho ao recolher.
            _ => 2.0 * m.folga + self.inteira.w,
        };
        let livre = m.largura - toma - 2.0 * (m.recuo + m.pega) - tracos - self.amb.lupa() * conta::ALCANCE * m.celula;
        let celula = conta::celula(n, livre, m.celula);
        let mut larguras: Vec<f32> = self
            .elems
            .iter()
            .map(|e| match e.tipo {
                _ if e.saindo.is_some() => 0.0,
                Tipo::Traco => m.traco,
                _ => celula,
            })
            .collect();
        if self.compacta {
            larguras.iter_mut().zip(&self.elems).filter(|(_, e)| e.tipo != Tipo::Lancador).for_each(|(w, _)| *w = 0.0);
        }
        self.metade_recolhida = (celula + 2.0 * (m.recuo + m.pega)) / 2.0;
        // Recolhida ou aberta, é o que está à vista que fica centrado no ponto escolhido.
        self.metade = (larguras.iter().sum::<f32>() + 2.0 * (m.recuo + m.pega)) / 2.0;
        let (centros, a, b) = conta::lugares(&larguras, m.largura / 2.0, m.recuo, m.pega);
        for ((e, c), w) in self.elems.iter_mut().zip(centros).zip(larguras) {
            if e.c != c && self.solto.as_ref() != Some(&e.chave) {
                go(&e.props, h!("c"), None, c, mola, Duration::ZERO)?;
            }
            e.c = c;
            if e.w != w {
                go(&e.props, h!("w"), None, w, mola, Duration::ZERO)?;
                e.w = w;
            }
        }
        for (n, era, v) in [(h!("a"), &mut self.a, a), (h!("b"), &mut self.b, b)] {
            if *era != v {
                go(&self.lente, n, None, v, mola, Duration::ZERO)?;
                *era = v;
            }
        }
        let cabe = celula / m.celula;
        if std::mem::replace(&mut self.cabe, cabe) != cabe {
            let z = (m.icone * cabe).round();
            self.lente.InsertScalar(h!("r"), conta::ALCANCE * celula)?;
            go(&self.lente, h!("z"), None, z, mola, Duration::ZERO)?;
        }
        let desce = if self.compacta { m.ate_o_meio(cabe) } else { 0.0 };
        if std::mem::replace(&mut self.desce, desce) != desce {
            go(&self.lente, h!("dy"), None, desce, mola, Duration::ZERO)?;
        }
        self.situa(mola)
    }

    /// Leva a ilha para `onde`. Só um número muda, então pode ser chamada a cada movimento da mão.
    pub fn situa(&mut self, mola: Option<Spring>) -> Result<()> {
        self.situa_com(1.0, mola)
    }
    fn situa_com(&mut self, s: f32, mola: Option<Spring>) -> Result<()> {
        let m = self.m;
        // Do lado do relógio sobra também o que a lupa alarga, para os ícones não passarem por cima dele.
        let lupa = self.amb.lupa() * conta::ALCANCE * m.celula / 2.0;
        let com_lupa = |r: f32| if self.juncao == Juncao::Nenhuma && r > m.folga { r + lupa } else { r };
        let (esquerda, direita) = (com_lupa(self.reserva.0), com_lupa(self.reserva.1));
        let ao_lado = matches!(self.juncao, Juncao::Esquerda | Juncao::Direita);
        // Do lado, é o conjunto que fica no meio.
        let normal = m.largura / 2.0 + if ao_lado { (esquerda - direita) * s / 2.0 } else { 0.0 };
        // Acima ou abaixo, o relógio pode ser o mais largo.
        let minima = if matches!(self.juncao, Juncao::Acima | Juncao::Abaixo) { self.inteira.w / 2.0 } else { 0.0 };
        let limites = |metade: f32| {
            let metade = metade.max(minima);
            let (menor, maior) = ((esquerda + metade) * s, m.largura - (direita + metade) * s);
            if menor <= maior {
                (menor, maior)
            } else {
                ((menor + maior) / 2.0, (menor + maior) / 2.0)
            }
        };
        self.limites = limites(self.metade);
        // Sem lugar no meio, fica o mais perto dele que dá, com os ícones do mesmo tamanho.
        let normal = normal.clamp(self.limites.0, self.limites.1);
        self.normal = normal;
        // Aberta, ela fica no meio do mesmo ponto em que estava recolhida, até onde a tela deixa.
        let pontos = limites(if self.so_o_primeiro { self.metade_recolhida } else { self.metade });
        self.centro_da_ilha = match self.onde {
            Onde::Coluna(i) => conta::coluna(i, pontos.0.min(normal), normal, pontos.1.max(normal)).clamp(self.limites.0, self.limites.1),
            Onde::Solta(x) => x.clamp(self.limites.0, self.limites.1),
        }
        .round();
        let dx = self.centro_da_ilha - m.largura / 2.0;
        self.dx = dx;
        let ponto = if let Onde::Solta(_) = self.onde { self.ponto } else { dx };
        for (n, era, v) in [(h!("dp"), &mut self.ponto, ponto), (h!("dm"), &mut self.mao, dx - ponto)] {
            if std::mem::replace(era, v) != v {
                go(&self.lente, n, None, v, mola, Duration::ZERO)?;
            }
        }
        self.situa_relogio(mola)
    }
    /// Onde fica o meio da ilha recolhida com o lugar de pegar em `x`.
    pub fn meio_na_mao(&self, x: f32) -> f32 {
        x + self.metade_recolhida - self.m.recuo - self.m.pega / 2.0
    }
    /// Encolhe até o primeiro ícone sem que o lugar de pegar, em `x`, saia da mão.
    pub fn recolhe_na_mao(&mut self, x: f32) -> Result<()> {
        let meio = self.meio_na_mao(x);
        self.onde = Onde::Solta(meio);
        // Com a mesma mola da largura, a borda que está na mão fica parada enquanto a outra vem.
        self.ponto = meio - self.m.largura / 2.0;
        go(&self.lente, h!("dp"), None, self.ponto, self.mov.panel(), Duration::ZERO)?;
        self.compacta(true, true)
    }
    /// O topo da dock dentro do monitor.
    pub fn no_topo(&mut self, y: f32, mola: Option<Spring>) -> Result<()> {
        if std::mem::replace(&mut self.topo, y) != y {
            go(&self.lente, h!("t"), None, y, mola, Duration::ZERO)?;
        }
        Ok(())
    }
    /// Mostra a dock `s` vezes maior sem repintar nada, até a cena ser refeita nesse tamanho.
    pub fn estica(&mut self, s: f32, mola: Option<Spring>) -> Result<()> {
        // Pedir de novo o mesmo tamanho faria a mola parar no meio e recomeçar.
        if std::mem::replace(&mut self.s, s) != s {
            go(&self.lente, h!("s"), None, s, mola, Duration::ZERO)?;
        }
        self.situa_com(s, mola)
    }

    /// Tira da árvore quem acabou de sair. Devolve se ainda falta alguém.
    pub fn faxina(&mut self) -> Result<bool> {
        let agora = Instant::now();
        let mut falta = false;
        for e in self.elems.extract_if(.., |e| {
            falta |= e.saindo.is_some_and(|t| t > agora);
            e.saindo.is_some_and(|t| t <= agora)
        }) {
            self.icones.Children()?.Remove(&e.casa)?;
            if let Some(p) = &e.ponto {
                self.pontos.Children()?.Remove(p)?;
            }
        }
        Ok(falta)
    }
    pub fn tem_saindo(&self) -> bool {
        self.elems.iter().any(|e| e.saindo.is_some())
    }

    /// Encolhe a dock até o primeiro ícone, ou a abre de novo. Com largura zero os outros somem.
    pub fn compacta(&mut self, sim: bool, anima: bool) -> Result<()> {
        self.abriu = (!sim && anima && self.compacta).then(Instant::now);
        self.compacta = sim;
        let t = if anima { self.mov.content_in() } else { Duration::ZERO };
        fade(&self.pontos, None, f32::from(!sim), t, Duration::ZERO)?;
        // Ao encolher não passa do ponto: na volta, um balanço parece defeito.
        self.arruma(if !anima {
            None
        } else if sim {
            self.mov.retreat()
        } else {
            self.mov.panel()
        })
    }

    pub(crate) fn cores_fortes(&self) -> Palette {
        self.amb.cores(0.2, self.cor_capa)
    }

    /// Com `mola`, a ilha estica ou encolhe até a largura nova.
    pub fn status(&mut self, s: Canto, mola: Option<Spring>) -> Result<()> {
        let cor_capa = s.musica.and_then(|m| m.capa.as_deref()).and_then(|i| accent_bgra(&i.bgra));
        if self.cor_capa != cor_capa {
            self.cor_capa = cor_capa;
            if self.amb.jeito.cor == Cor::Capa {
                self.p = self.amb.cores(0.0, cor_capa);
                let forte = self.amb.cores(0.2, cor_capa);
                let c = &self.gfx.compositor;
                self.ilha.tingir(c, &self.p)?;
                self.direita.tingir(c, &self.p)?;
                self.etiqueta.tingir(c, &forte)?;
                self.previa.tingir(c, forte)?;
            }
        }
        let k = self.amb.escala;
        let (lado, em_pe) = (self.amb.lado, self.amb.em_pe());
        let (mut partes, mut w) = pintura::partes(s, &self.gfx.shared, em_pe);
        let h = (pintura::ALTURA_STATUS * k).round();
        self.inteira.w = (w * k).ceil();
        self.relogio_logico = w;
        let vistas: Vec<_> = partes.iter().filter(|p| p.0 != Parte::Pega).map(|(p, r)| (*p, lado::para_tela(lado, h / k, *r))).collect();
        let (lw, lh) = if em_pe { (h / k, self.inteira.w / k) } else { (self.inteira.w / k, h / k) };
        self.camada_status.paint(lw, lh, k, |q| pintura::status(q, s, &vistas, em_pe, &self.p, cor_capa))?;
        // Com só a hora, a sobra à direita iguala a dos pontinhos e não mostra o vizinho.
        let (mut corre, mut sobra, mut margem) = (0.0, 0.0, (pintura::ATE_A_PEGA * k).round());
        let presa = self.juncao != Juncao::Nenhuma;
        if self.so_a_hora {
            margem = (pintura::margem_da_hora(presa) * k).round();
            sobra = margem;
            let hora = |v: &[(Parte, Rect)]| v.iter().find(|p| p.0 == Parte::Relogio).map_or(0.0, |p| p.1.x);
            let era = hora(&partes);
            (partes, w) = pintura::so_a_hora(partes, presa);
            corre = ((hora(&partes) - era) * k).round();
        }
        fade(&self.pega_relogio, None, f32::from(!(self.so_a_hora && presa)), self.mov.content_in(), Duration::ZERO)?;
        let w = (w * k).ceil();
        self.partes = partes.into_iter().map(|(p, a)| (p, a.scale(k))).collect();
        self.ret_status.h = h;
        for (n, era, v) in [(h!("w"), &mut self.ret_status.w, w), (h!("o"), &mut self.corre, corre), (h!("f"), &mut self.sobra, sobra), (h!("i"), &mut self.margem, margem)] {
            if std::mem::replace(era, v) != v {
                go(&self.direita.props, n, None, v, mola, Duration::ZERO)?;
            }
        }
        self.situa_relogio(mola)?;
        self.desvia(mola)
    }

    /// Os pontos escolhidos para as duas barras.
    pub fn lugares(&mut self, o: &Opcoes) -> Result<()> {
        self.onde = Onde::Coluna(o.coluna);
        self.so_o_primeiro = o.modo(false) == Recolher::Um;
        self.junta(o.juncao)?;
        self.perto = None;
        self.juntas = o.linha == o.relogio_linha && o.juncao == Juncao::Nenhuma;
        self.onde_relogio = Onde::Coluna(conta::coluna_do_relogio(o.relogio_coluna, self.juntas));
        self.desvia(None)
    }
    /// Gruda as duas barras, ou as separa. O vidro do relógio dá lugar ao dos ícones, que cresce até ele.
    pub fn junta(&mut self, como: Juncao) -> Result<()> {
        if como != Juncao::Nenhuma && como != self.juncao {
            let k = self.amb.escala;
            let (t, alta) = (k.round().max(1.0), (34.0 * k).round());
            let deitada = |y: String| (format!("Vector3({}, {y}, 0)", 14.0 * k), format!("Vector2(Max(g.w - {}, 0), {t})", 28.0 * k));
            let em_pe = |x: String| (format!("Vector3({x}, (g.h - {alta}) / 2, 0)"), format!("Vector2({t}, {alta})"));
            let (onde, medida) = match como {
                Juncao::Esquerda => em_pe(format!("g.w - {t}")),
                Juncao::Direita => em_pe("0".into()),
                Juncao::Acima => deitada(format!("g.h - {}", (3.0 * k).round())),
                _ => deitada(format!("{}", (3.0 * k).round())),
            };
            for (n, f) in [(h!("Offset"), onde), (h!("Size"), medida)] {
                let e = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
                e.SetReferenceParameter(h!("g"), &self.direita.props)?;
                self.divisa.StartAnimation(n, &e)?;
            }
        }
        self.juncao = como;
        fade(&self.divisa, None, f32::from(como != Juncao::Nenhuma), self.mov.content_in(), Duration::ZERO)?;
        self.direita.some(f32::from(como == Juncao::Nenhuma), self.mov.content_in())
    }
    /// Vê de que lado as duas grudariam, com uma delas na mão. O vidro do relógio esmaece para avisar.
    pub fn encosta(&mut self) -> Result<()> {
        let icones = rect(self.a + self.dx, self.topo_ilha(), self.b - self.a, self.m.fundo - self.topo_ilha());
        let lado = conta::lado(icones, self.ret_status, 16.0 * self.amb.escala, self.perto);
        if lado.is_some() != std::mem::replace(&mut self.perto, lado).is_some() {
            self.direita.some(if lado.is_some() { 0.35 } else { 1.0 }, self.mov.content_in())?;
        }
        Ok(())
    }
    /// Quanto o relógio acrescenta à altura da dos ícones.
    fn andar(&self) -> f32 {
        self.ret_status.h - (4.0 * self.amb.escala).round()
    }
    /// O menor `sobe` da dos ícones, para o relógio caber embaixo dela, e o que ele toma em cima.
    pub fn empilha(&self) -> (i32, i32) {
        match self.juncao {
            Juncao::Abaixo => (self.andar() as i32, 0),
            Juncao::Acima => (0, self.andar() as i32),
            _ => (0, 0),
        }
    }
    /// O vidro à vista em volta dos ícones, com o relógio quando estão juntos.
    pub fn ret_placa(&self) -> Rect {
        let [y, h, e, d, p, _] = self.placa;
        let w = (self.b - self.a).max(p);
        rect((self.a + self.b - w) / 2.0 + self.dx - e, y, w + e + d, h)
    }
    fn veste_ilha(&mut self, mola: Option<Spring>) -> Result<()> {
        let m = self.m;
        let h = m.fundo - self.topo_ilha();
        let (w, andar) = (self.ret_status.w, self.andar());
        let nova = match self.juncao {
            Juncao::Nenhuma => [m.fundo - h, h, 0.0, 0.0, 0.0, 0.0],
            Juncao::Esquerda => [m.fundo - h, h, w, 0.0, 0.0, 0.0],
            Juncao::Direita => [m.fundo - h, h, 0.0, w, 0.0, 0.0],
            Juncao::Acima => [m.fundo - h - andar, h + andar, 0.0, 0.0, w, 1.0],
            Juncao::Abaixo => [m.fundo - h, h + andar, 0.0, 0.0, w, 0.0],
        };
        let era = std::mem::replace(&mut self.placa, nova);
        for (i, n) in [h!("y"), h!("h"), h!("e"), h!("d"), h!("p"), h!("v")].into_iter().enumerate() {
            if era[i] != nova[i] {
                go(if i == 5 { &self.lente } else { &self.ilha.props }, n, None, nova[i], mola, Duration::ZERO)?;
            }
        }
        Ok(())
    }
    /// Na mão, uma barra passa por qualquer lugar; ao ser solta é que a dos ícones desvia.
    pub fn solta_as_duas(&mut self) -> Result<()> {
        self.juntas = false;
        self.desvia(None)
    }
    fn desvia(&mut self, mola: Option<Spring>) -> Result<()> {
        let f = self.m.folga;
        let reserva = match self.juncao {
            // O que está à vista é que fica no meio, também com as duas recolhidas.
            Juncao::Esquerda => (f + self.ret_status.w, f),
            Juncao::Direita => (f, f + self.ret_status.w),
            Juncao::Nenhuma if self.juntas => {
                let toma = self.inteira.w + 2.0 * f;
                if matches!(self.onde_relogio, Onde::Coluna(..0)) {
                    (toma, f)
                } else {
                    (f, toma)
                }
            }
            _ => (f, f),
        };
        if std::mem::replace(&mut self.reserva, reserva) != reserva && !self.elems.is_empty() {
            self.arruma(mola.or(self.mov.panel()))?;
        }
        Ok(())
    }

    /// O menor, o normal e o maior meio que a barra do relógio pode ter.
    pub fn limites_relogio(&self) -> (f32, f32, f32) {
        let ponta = self.m.folga + self.inteira.w / 2.0;
        (ponta, self.m.largura / 2.0, self.m.largura - ponta)
    }
    /// Em pé, a do relógio, mais fina, anda isto para ficar no mesmo eixo da dos ícones.
    fn para_o_eixo(&self) -> f32 {
        if self.amb.em_pe() {
            ((self.m.ilha - self.ret_status.h) / 2.0).round()
        } else {
            0.0
        }
    }
    /// Quanto a do relógio está acima do lugar normal, vista onde está, junta ou não.
    pub fn relogio_visto(&self) -> i32 {
        self.amb.sobe + (self.m.fundo - self.ret_status.bottom() - self.para_o_eixo()) as i32
    }
    /// Onde ficaria a do relógio nesta coluna, do jeito que ela está agora, aberta ou recolhida.
    pub fn relogio_na_coluna(&self, i: i8) -> Rect {
        let l = self.limites_relogio();
        let (w, visivel) = (self.inteira.w, self.ret_status.w);
        Rect { x: conta::coluna(i, l.0, l.1, l.2) - w / 2.0 + (w - visivel) * apoio(i), ..self.ret_status }
    }
    /// O maior tamanho, em por cento, em que todos os ícones ainda cabem inteiros num lado com `largura` pixels.
    pub fn maior_tamanho(&self, largura: i32, escala: f32) -> u8 {
        let conta_de = |t: fn(&Tipo) -> bool| self.elems.iter().filter(|e| e.saindo.is_none() && t(&e.tipo)).count() as f32;
        let icones = 56.0 * conta_de(|t| *t != Tipo::Traco) + 18.0 * conta_de(|t| *t == Tipo::Traco) + 36.0 + self.amb.lupa() * conta::ALCANCE * 56.0;
        let precisa = match self.juncao {
            Juncao::Acima | Juncao::Abaixo => icones.max(self.relogio_logico) + 22.0,
            Juncao::Nenhuma if !self.juntas => icones + 22.0,
            Juncao::Nenhuma => icones + self.relogio_logico + 33.0,
            _ => icones + self.relogio_logico + 22.0,
        };
        (largura as f32 / (escala * precisa) * 99.0).clamp(0.0, 255.0) as u8
    }
    /// Leva a barra do relógio para `onde_relogio`, à altura de `sobe_relogio`.
    pub fn situa_relogio(&mut self, mola: Option<Spring>) -> Result<()> {
        let (m, w) = (self.m, self.inteira.w);
        let l = self.limites_relogio();
        // `apoio`: a borda que fica parada quando ela encolhe até a hora.
        let (meio, apoio) = match self.onde_relogio {
            Onde::Coluna(i) => (conta::coluna(i, l.0, l.1, l.2), apoio(i)),
            // Na mão pode estar recolhida, e vai até onde o que se vê alcança.
            Onde::Solta(x) => (x.clamp(m.folga + self.ret_status.w / 2.0, m.largura - m.folga - self.ret_status.w / 2.0), 0.5),
        };
        let (h, visivel) = (self.ret_status.h, self.ret_status.w);
        // Preso, o lugar é contado a partir de uma borda da ilha (`n`: 0 a esquerda, 1 a direita), que se mexe com a lente.
        let (x, y, gx, preso, n, apoio) = match self.juncao {
            // As contas partem do topo da dos ícones.
            Juncao::Nenhuma => {
                let x = (meio - w / 2.0).round();
                (x, m.fundo - h - self.para_o_eixo() + (self.amb.sobe - self.sobe_relogio) as f32, (x + (w - visivel) * apoio).round(), 0.0, 0.0, apoio)
            }
            j => {
                let r = self.grudado(j);
                let (gx, n, apoio) = match j {
                    Juncao::Esquerda => (-visivel, 0.0, 1.0),
                    Juncao::Direita => (0.0, 1.0, 0.0),
                    _ => (-visivel / 2.0, 0.5, 0.5),
                };
                (r.x, r.y, gx, 1.0, n, apoio)
            }
        };
        let centro = match apoio {
            0.5 => meio,
            _ => m.largura * apoio,
        };
        // O pé do conjunto fica parado; com o relógio embaixo, o pé é o dele.
        let pe = m.altura + self.empilha().0 as f32;
        self.centro.SetCenterPoint(v3(m.largura / 2.0, pe))?;
        let topo = self.topo + y - (m.fundo - h);
        let (cm, cx, cy) = if preso == 1.0 { (1.0, 0.0, pe - (topo - self.topo)) } else { (0.0, centro, m.altura + self.para_o_eixo()) };
        for (n, v) in [(h!("cm"), cm), (h!("cx"), cx), (h!("cy"), cy)] {
            self.lente.InsertScalar(n, v)?;
        }
        let era = std::mem::replace(&mut self.preso, (gx, preso, n));
        if era.2 != n {
            self.direita.props.InsertScalar(h!("n"), n)?;
        }
        for (nome, era, v) in [(h!("x"), era.0, gx), (h!("m"), era.1, preso)] {
            if era != v {
                go(&self.direita.props, nome, None, v, mola, Duration::ZERO)?;
            }
        }
        self.relogio_no_topo(topo, mola)?;
        // Com o ponteiro nos ícones, o que está acima deles sobe.
        let y = if self.sobre && self.juncao == Juncao::Acima { y - self.amb.lupa() * m.icone * self.cabe } else { y };
        self.inteira = rect(x, y, w, h);
        (self.ret_status.x, self.ret_status.y) = (x + (w - visivel) * apoio, y);
        self.veste_ilha(mola)
    }
    /// O lugar da barra do relógio, aberta, grudada deste lado dos ícones.
    pub fn grudado(&self, como: Juncao) -> Rect {
        let (a, b, topo) = (self.a + self.dx, self.b + self.dx, self.topo_ilha());
        let (w, h, fundo) = (self.inteira.w, self.ret_status.h, self.m.fundo);
        let no_meio = fundo - ((fundo - topo + h) / 2.0).round();
        let (x, y) = match como {
            Juncao::Esquerda => (a - w, no_meio),
            Juncao::Direita => (b, no_meio),
            Juncao::Acima => ((a + b - w) / 2.0, topo - self.andar()),
            _ => ((a + b - w) / 2.0, fundo - h + self.andar()),
        };
        rect(x, y, w, h)
    }
    /// Mostra onde a barra na mão vai parar, em pixels do monitor, ou deixa de mostrar.
    pub fn destino(&self, r: Option<Rect>) -> Result<()> {
        match r {
            Some(r) => self.fantasma.go(r, self.amb.canto(20.0, r.h / self.amb.escala), self.mov.follow(), self.mov.content_in()),
            None => self.fantasma.hide(self.mov.content_in()),
        }
    }
    /// O topo da barra do relógio dentro do monitor.
    fn relogio_no_topo(&mut self, y: f32, mola: Option<Spring>) -> Result<()> {
        if std::mem::replace(&mut self.topo_relogio, y) != y {
            go(&self.lente, h!("u"), None, y, mola, Duration::ZERO)?;
        }
        Ok(())
    }
    /// O trecho da borda de baixo da tela que chama a barra do relógio.
    pub fn trecho(&self) -> (f32, f32) {
        let (r, f) = (self.inteira, self.m.folga + 1.0);
        (if r.x <= f { 0.0 } else { r.x }, if r.right() >= self.m.largura - f { self.m.largura } else { r.right() })
    }
    /// Quais barras este ponto chama, a dos ícones e a do relógio.
    pub fn barras_em(&self, x: f32, y: f32, faixa: f32) -> [bool; 2] {
        let r = self.ret_status;
        let no_relogio = match self.juncao {
            Juncao::Nenhuma => None,
            Juncao::Esquerda => Some(x < r.right()),
            Juncao::Direita => Some(x >= r.x),
            Juncao::Acima => Some(y < r.bottom()),
            Juncao::Abaixo => Some(y >= r.y),
        };
        if let Some(sim) = no_relogio {
            let na_previa = self.previa.dona.is_some() && self.previa.ret.contains(x, y);
            return [!sim || na_previa, sim && !na_previa];
        }
        if self.previa.dona.is_some() && self.previa.ret.contains(x, y) {
            return [true, false];
        }
        let (de, ate) = self.trecho();
        let no_trecho = x >= de && x < ate;
        if y >= self.m.altura + self.amb.sobe as f32 - faixa {
            // Uma acima da outra, o mesmo pedaço da borda é das duas.
            return [!no_trecho || !self.juntas, no_trecho];
        }
        let nela = no_trecho && y >= self.inteira.y && (self.sobe_relogio == 0 || y < self.inteira.bottom());
        [!nela, nela]
    }

    /// A ilha central que recebe o ponteiro. Com o ponteiro nela, sobe até o topo do ícone crescido.
    pub fn alvo(&self) -> Rect {
        let y = if self.sobre { self.topo_crescido() } else { self.topo_ilha() };
        rect(self.a + self.dx, y, self.b - self.a, self.m.fundo - y)
    }
    /// O meio da ilha central.
    pub fn meio(&self) -> f32 {
        (self.a + self.b) / 2.0 + self.dx
    }
    /// O ponto está no espaço de pegar a dock.
    pub fn na_pega(&self, x: f32) -> bool {
        (self.a + self.m.recuo..self.a + self.m.recuo + self.m.pega).contains(&(x - self.dx))
    }
    pub fn topo_ilha(&self) -> f32 {
        self.m.fundo - self.m.ilha + self.m.icone * (1.0 - self.cabe)
    }
    pub fn topo_crescido(&self) -> f32 {
        self.m.chao - self.m.maior * self.cabe
    }
    pub fn elem_em(&self, x: f32) -> Option<usize> {
        conta::acerto(x - self.dx, self.elems.iter().map(|e| (e.c, e.w)))
    }
    pub fn parte_em(&self, x: f32) -> Option<Parte> {
        let x = x - self.ret_status.x;
        self.partes.iter().find(|(_, r)| x >= r.x && x < r.right()).map(|p| p.0)
    }
    /// Meio e topo do ícone crescido, para o menu.
    pub fn topo(&self, i: usize) -> (f32, f32) {
        (self.elems[i].c + self.dx, self.topo_crescido() - 10.0 * self.amb.escala)
    }

    /// O ponteiro anda sobre a ilha central. Devolve se acabou de entrar.
    pub fn lente(&mut self, x: f32) -> Result<bool> {
        let entrou = !std::mem::replace(&mut self.sobre, true);
        if self.amb.jeito.zoom == Zoom::Icone {
            let quem = self.elem_em(x).filter(|i| self.elems[*i].tipo != Tipo::Traco).map(|i| self.elems[i].chave.clone());
            self.foca(quem)?;
            return Ok(entrou);
        }
        let x = x - self.dx;
        let antes = std::mem::replace(&mut self.olho, x);
        let perto = !entrou || self.saiu.take().is_some_and(|t| t.elapsed() <= ENCOLHE);
        // Uma animação até o ponteiro recomeçaria a cada aviso do mouse, antes do primeiro quadro, e a lente só
        // andaria com ele parado. Ela vai direto; só um salto, com ela ainda à vista, é que desliza.
        if perto && (entrou || (x - antes).abs() > self.m.celula) && !self.mov.reduced {
            go(&self.lente, h!("q"), Some(antes - x), 0.0, Some(SEGUE), Duration::ZERO)?;
        } else if entrou {
            go(&self.lente, h!("q"), None, 0.0, None, Duration::ZERO)?;
        }
        self.lente.InsertScalar(h!("o"), x)?;
        if entrou {
            // Saindo de trás do primeiro, os ícones chegam ao lugar antes de crescer: as duas coisas de uma vez embolam.
            let espera = if self.abriu.take().is_some_and(|t| t.elapsed() < ABRE) { ABRE } else { Duration::ZERO };
            go(&self.lente, h!("k"), None, self.amb.lupa(), mola_lente(&self.mov), espera)?;
            self.situa_relogio(None)?;
        }
        Ok(entrou)
    }
    /// O ponteiro saiu, ou começou a arrastar. Devolve se estava lá.
    /// Cresce só este ícone.
    fn foca(&mut self, quem: Option<String>) -> Result<()> {
        if self.foco == quem {
            return Ok(());
        }
        let era = std::mem::replace(&mut self.foco, quem);
        for (chave, z) in [(&era, 0.0), (&self.foco, self.amb.cresce())] {
            if let Some(e) = self.elems.iter().find(|e| Some(&e.chave) == chave.as_ref()) {
                go(&e.props, h!("z"), None, z, mola_lente(&self.mov), Duration::ZERO)?;
            }
        }
        Ok(())
    }
    pub fn solta_lente(&mut self) -> Result<bool> {
        let estava = std::mem::replace(&mut self.sobre, false);
        if estava {
            self.foca(None)?;
            self.saiu = Some(Instant::now());
            go(&self.lente, h!("k"), None, 0.0, mola_lente(&self.mov), Duration::ZERO)?;
            self.situa_relogio(None)?;
        }
        Ok(estava)
    }

    pub fn realca(&self, p: Option<Parte>) -> Result<()> {
        // Onde se arrasta o volume não é um botão.
        match p.filter(|p| *p != Parte::Nivel).and_then(|p| self.partes.iter().find(|x| x.0 == p)) {
            Some((_, r)) => self.realce.go(*r, 11.0 * self.amb.escala, self.mov.follow(), self.mov.content_in()),
            None => self.realce.hide(self.mov.content_in()),
        }
    }
    pub fn aperta_parte(&self, sim: bool) -> Result<()> {
        self.realce.squeeze(if sim { 2.5 * self.amb.escala } else { 0.0 }, self.mov.feedback())
    }

    /// Mostra um nome sobre o ponto `c` em repouso, ou esconde a etiqueta.
    pub fn dica(&mut self, nova: Option<(String, f32, bool)>) -> Result<()> {
        let k = self.amb.escala;
        let Some((texto, c, no_icone)) = nova else {
            if self.dica.take().is_some() {
                fade(&self.etiqueta.raiz, None, 0.0, self.mov.content_out(), Duration::ZERO)?;
            }
            return Ok(());
        };
        let era = self.dica.replace((texto.clone(), c));
        if era.as_ref().is_some_and(|e| e.0 == texto && e.1 == c) {
            return Ok(());
        }
        if era.as_ref().is_none_or(|e| e.0 != texto) {
            let estilo = TextStyle { size: 13.0, weight: 500, align: Align::Center, color: self.p.text, wrap: false };
            let maximo = if self.amb.em_pe() { 220.0 } else { 320.0 };
            let w = (((self.gfx.shared.measure(&texto, estilo.size, estilo.weight, None).0 + 24.0).min(maximo) * k) / 2.0).ceil() * 2.0;
            self.camada_etiqueta.paint(w / k, 28.0, k, |q| q.text(&texto, rect(8.0, 0.0, q.size.0 - 16.0, 27.0), estilo))?;
            self.larga_dica = w;
            let baixa = (28.0 * k).round();
            let (pw, ph) = if self.amb.em_pe() { (baixa, w) } else { (w, baixa) };
            self.etiqueta.props.InsertScalar(h!("w"), pw)?;
            self.etiqueta.props.InsertScalar(h!("h"), ph)?;
            self.pe_etiqueta.SetTransformMatrix(lado::desvira(self.amb.lado, ph))?;
        }
        let alta = if self.amb.em_pe() { self.larga_dica } else { 28.0 * k };
        // Encostada na borda oposta, a do relógio não tem espaço acima.
        let sem_espaco = !no_icone && self.topo + self.ret_status.y < alta + 10.0 * k;
        let base = if no_icone { self.topo_crescido() - self.empilha().1 as f32 } else { self.ret_status.y };
        self.etiqueta.props.InsertScalar(h!("x"), f32::from(no_icone))?;
        // Nos ícones a fórmula já soma o quanto a ilha está para o lado.
        let c = if no_icone { c - self.dx } else { c };
        self.etiqueta.props.InsertScalar(h!("y"), (if sem_espaco { self.ret_status.bottom() + 7.0 * k } else { base - 7.0 * k - alta }).round())?;
        go(&self.etiqueta.props, h!("c"), None, c, (era.is_some() && !self.mov.reduced).then_some(SEGUE), Duration::ZERO)?;
        if era.is_none() {
            fade(&self.etiqueta.raiz, None, 1.0, self.mov.content_out(), Duration::ZERO)?;
        }
        Ok(())
    }

    pub fn aperta(&self, chave: &str, sim: bool) -> Result<()> {
        let Some(e) = self.elems.iter().find(|e| e.chave == chave) else { return Ok(()) };
        scale(&e.dentro, None, if sim { 0.88 } else { 1.0 }, if sim { self.mov.feedback() } else { self.mov.bounce() }, Duration::ZERO)?;
        self.escurece(e, sim)
    }
    fn escurece(&self, e: &Elem, sim: bool) -> Result<()> {
        let Some(v) = &e.escuro else { return Ok(()) };
        fade(v, None, sim as u8 as f32, self.mov.content_out(), Duration::ZERO)
    }
    pub fn pula(&self, chave: &str) -> Result<()> {
        let Some(e) = self.elems.iter().find(|e| e.chave == chave) else { return Ok(()) };
        // `dentro` é medido no tamanho grande.
        hop(&e.dentro.cast()?, 22.0 * self.amb.escala * self.m.maior / self.m.icone, self.mov.hop())
    }

    /// Ergue o ícone que vai ser arrastado.
    pub fn ergue(&self, chave: &str, sim: bool) -> Result<()> {
        let Some(e) = self.elems.iter().find(|e| e.chave == chave) else { return Ok(()) };
        if sim {
            let filhos = self.icones.Children()?;
            filhos.Remove(&e.casa)?;
            filhos.InsertAtTop(&e.casa)?;
        }
        self.escurece(e, false)?;
        scale(&e.dentro, None, if sim { 1.14 } else { 1.0 }, self.mov.follow(), Duration::ZERO)?;
        go(&e.dentro, h!("Offset.Y"), None, if sim { -10.0 * self.amb.escala } else { 0.0 }, self.mov.follow(), Duration::ZERO)
    }
    pub fn arrasta(&self, chave: &str, x: f32) -> Result<()> {
        let Some(e) = self.elems.iter().find(|e| e.chave == chave) else { return Ok(()) };
        go(&e.props, h!("c"), None, (x - self.dx).clamp(self.a, self.b), None, Duration::ZERO)
    }
    /// Solta o arrastado de volta no lugar que é dele agora.
    pub fn assenta(&mut self, chave: &str) -> Result<()> {
        self.solto = None;
        let Some(e) = self.elems.iter().find(|e| e.chave == chave) else { return Ok(()) };
        go(&e.props, h!("c"), None, e.c, self.mov.follow(), Duration::ZERO)?;
        self.ergue(chave, false)
    }
    pub fn centro(&self, chave: &str) -> Option<f32> {
        self.elems.iter().find(|e| e.chave == chave).map(|e| e.c + self.dx)
    }
    /// Início e largura das células dos fixados, que vêm logo depois do lançador.
    pub fn celulas(&self) -> (f32, f32) {
        self.elems.first().map_or((0.0, 1.0), |e| (e.c + self.dx + e.w / 2.0, e.w))
    }

    pub fn desliza(&self, visivel: bool) -> Result<()> {
        self.leva(&self.palco, visivel, self.amb.sobe.max(self.sobe_relogio))
    }
    /// Quanto cada barra está acima do lugar normal.
    pub fn sobe(&self, qual: usize) -> i32 {
        if qual == 0 || self.juncao != Juncao::Nenhuma {
            self.amb.sobe - self.empilha().0
        } else {
            self.sobe_relogio
        }
    }
    fn leva(&self, v: &ContainerVisual, visivel: bool, sobe: i32) -> Result<()> {
        let y = if visivel { 0.0 } else { self.fundura() };
        // Longe da borda da tela não há para onde sair: some no lugar.
        let some = !visivel && sobe > 0;
        fade(v, None, f32::from(!some), self.mov.content_in(), Duration::ZERO)?;
        go(v, h!("Offset.Y"), None, y, if visivel { self.mov.panel() } else { self.mov.retreat() }, Duration::ZERO)
    }
    pub fn fora(&self) -> Result<()> {
        glide(&self.palco, 0.0, self.fundura(), None)
    }
    /// O mesmo só com uma das barras.
    pub fn desliza_barra(&self, qual: usize, visivel: bool) -> Result<()> {
        self.leva(&self.barras[qual], visivel, self.sobe(qual))
    }
    pub fn barra_fora(&self, qual: usize) -> Result<()> {
        // Longe da borda da tela, descer não basta para ela sumir.
        fade(&self.barras[qual], None, f32::from(self.sobe(qual) == 0), Duration::ZERO, Duration::ZERO)?;
        glide(&self.barras[qual], 0.0, self.fundura(), None)
    }
    /// Quanto descer para sair da tela, com a sombra.
    fn fundura(&self) -> f32 {
        let (abaixo, acima) = self.empilha();
        self.m.ilha + self.m.folga + 40.0 * self.amb.escala + (abaixo + acima) as f32
    }
}

/// A borda da barra do relógio que fica parada quando ela se recolhe na coluna `i`: 0 a esquerda, 1 a direita.
fn apoio(i: i8) -> f32 {
    f32::from(i.clamp(-2, 2) / 2) / 2.0 + 0.5
}

/// Sem passar do ponto: um crescimento que balança faz os vizinhos tremerem.
fn mola_lente(m: &Motion) -> Option<Spring> {
    (!m.reduced).then_some(Spring::new(24.0, 1.0))
}

/// 0 fechado, 1 aberto, 2 ativo.
fn aceso(i: &ItemDock) -> u8 {
    match (i.ativo, i.janelas.is_empty()) {
        (true, _) => 2,
        (_, false) => 1,
        _ => 0,
    }
}

pub fn mesmo_icone(a: &ItemDock, b: &ItemDock) -> bool {
    match (&a.icone, &b.icone) {
        (Some(x), Some(y)) => std::sync::Arc::ptr_eq(x, y) || x == y,
        (None, None) => true,
        _ => false,
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn cabe_em_monitores_de_origem_e_escala_diferentes() {
        for (x, fundo, largura, altura, escala) in [(0, 1080, 1920, 1080, 1.25), (-2560, 1240, 2560, 1440, 1.5), (1920, -40, 1280, 720, 1.0), (-1080, 1500, 1080, 1920, 2.0)] {
            let amb = Ambiente {
                x,
                fundo,
                largura,
                altura,
                escala,
                escuro: true,
                transparente: false,
                destaque: Color::WHITE,
                calmo: false,
                sobe: 0,
                jeito: Aparencia::default(),
                lado: Lado::Embaixo,
                tela: (0, 0, 0, 0),
            };
            let m = Medidas::novas(largura, escala, conta::CRESCE, false);
            let y = amb.topo(48, &m);
            assert_eq!(y + m.altura as i32, fundo - 48);
            assert!(y >= fundo - altura && m.largura as i32 == largura);
            assert_eq!(m.ilha, (70.0 * escala).round());
        }
    }
    #[test]
    fn o_texto_se_le_em_qualquer_cor_de_vidro() {
        for escuro in [true, false] {
            for cor in [Cor::Nenhuma, Cor::Capa, Cor::Azul, Cor::Roxo, Cor::Rosa, Cor::Vermelho, Cor::Laranja, Cor::Verde] {
                let jeito = Aparencia { cor, vidro: Jeito::Fosco, ..Default::default() };
                let amb = Ambiente {
                    x: 0,
                    fundo: 1080,
                    largura: 1920,
                    altura: 1080,
                    escala: 1.0,
                    escuro,
                    transparente: false,
                    destaque: Color::WHITE,
                    calmo: false,
                    sobe: 0,
                    jeito,
                    lado: Lado::Embaixo,
                    tela: (0, 0, 0, 0),
                };
                for capa in [None, Some(Color::from_hsl(210.0, 0.8, 0.6)), Some(Color::from_hsl(45.0, 0.85, 0.65))] {
                    let p = amb.cores(0.0, capa);
                    for c in [p.tint.0, p.tint.1] {
                        assert!(p.text.contrast(c.alpha(1.0)) > 4.5, "{escuro} {cor:?} {}", p.text.contrast(c.alpha(1.0)));
                    }
                }
            }
        }
    }
    #[test]
    fn a_mesma_folga_nas_bordas_e_no_meio_o_meio() {
        for lado in [Lado::Embaixo, Lado::Esquerda] {
            let mut amb = Ambiente {
                x: 0,
                fundo: 1080,
                largura: 1920,
                altura: 1080,
                escala: 1.25,
                escuro: true,
                transparente: false,
                destaque: Color::WHITE,
                calmo: false,
                sobe: 0,
                jeito: Aparencia::default(),
                lado,
                tela: (0, 0, 0, 0),
            };
            let m = amb.medidas();
            // O alto e o pé do vidro dos ícones, no monitor.
            let vidro = |a: &Ambiente| (a.topo(0, &m) as f32 + m.fundo - m.ilha, a.topo(0, &m) as f32 + m.fundo);
            assert_eq!(1080.0 - vidro(&amb).1, m.folga);
            amb.sobe = conta::linha(4, amb.cheio());
            assert!((vidro(&amb).0 - m.folga).abs() <= 1.0);
            amb.sobe = conta::linha(2, amb.cheio());
            assert!(((vidro(&amb).0 + vidro(&amb).1) / 2.0 - 540.0).abs() <= 1.0);
        }
    }

    #[test]
    fn recolhida_o_icone_fica_no_meio_do_vidro() {
        for k in [0.7, 0.85, 1.0, 1.0625, 1.25, 1.5, 2.0] {
            for em_pe in [false, true] {
                let m = Medidas::novas(1920, k, 0.6, em_pe);
                let pe = m.chao + m.ate_o_meio(1.0);
                let (acima, abaixo) = (pe - m.icone - (m.fundo - m.ilha), m.fundo - pe);
                assert!((acima - abaixo).abs() <= 1.0, "{k} {em_pe}: {acima} e {abaixo}");
            }
        }
    }
}
