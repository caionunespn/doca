//! O que se vê: fundo, busca, ícones, achados, a pasta aberta e o app que se arrasta. O compositor anima; aqui só se pinta o que mudou.
use crate::ambiente::Ambiente;
use crate::faixa::{pintar_icone, quadro, Faixa, Vista};
use crate::fundo::Foto;
use crate::grade::{Grade, ICONE};
use crate::modelo::{Coisa, Modelo};
use doca_idioma::t;
use doca_tipos::{Achado, Edicao, Imagem, TipoAchado};
use smooth_compose::glass::{fade, go, scale, ui_color, zoom};
use smooth_compose::parts::{glide, Caret};
use smooth_compose::{Align, Bitmap, Gfx, Layer, Painter, TextStyle};
use smooth_shapes::color::{rgb, Color};
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// Lado do ícone de um achado.
const ICONE_ACHADO: f32 = 34.0;
/// Uma busca pela metade, como "2+", ainda não acha nada; o aviso espera a pessoa parar.
const ANTES_DO_NADA: Duration = Duration::from_millis(350);
const CANTO: f32 = 16.0;
/// O quadro em volta de um app que vai virar pasta.
const MOLDURA: f32 = 92.0;
const NOITE: Color = rgb(0x0b0d14);

pub fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// Um achado: o vidro com os textos, e o ícone por cima, que cresce sob o ponteiro.
struct Cartao {
    raiz: ContainerVisual,
    vidro: Layer,
    icone: Layer,
    onde: Rect,
    pintado: Achado,
}

/// O cartão da pasta aberta. É sempre o mesmo; fechado, só não se vê.
struct Dentro {
    raiz: ContainerVisual,
    vidro: Layer,
    nome: Layer,
    pintado: Option<(String, Option<Edicao>)>,
    cursor: Caret,
    faixa: Faixa,
    aberta: Option<String>,
    onde: Rect,
}

/// O app que se arrasta, por cima de tudo.
struct Solto {
    camada: Layer,
    app: Option<String>,
    /// Do ponteiro ao canto do ícone, em pixels.
    pego: (f32, f32),
}

pub struct Cena {
    gfx: Rc<Gfx>,
    pub amb: Ambiente,
    pub grade: Grade,
    fundo: Layer,
    /// Guardada para pintar de novo se o monitor ou a placa mudar com ele aberto.
    pub foto: Option<Foto>,
    tinta: SpriteVisual,
    conteudo: ContainerVisual,
    /// Tudo o que some atrás de uma pasta aberta.
    atras: ContainerVisual,
    faixa: Faixa,
    dentro: Dentro,
    solto: Solto,
    /// O quadro que nasce em volta de um app quando outro vai se juntar a ele.
    moldura: Layer,
    mirado: Option<String>,
    busca: Layer,
    /// Quanto do começo de uma busca comprida ficou para fora do campo.
    sobra: Cell<f32>,
    cursor: Caret,
    vazio: Layer,
    avisando_vazio: bool,
    lista: ContainerVisual,
    cartoes: HashMap<String, Cartao>,
    realce_achado: Layer,
    /// O tamanho com que o realce dos achados está à vista.
    realcado_achado: Option<(f32, f32)>,
    /// Sumindo; vão embora na próxima `varrer`.
    saindo: Vec<ContainerVisual>,
    pub sob_ponteiro: Option<String>,
    apertado: Option<String>,
}

impl Cena {
    pub fn nova(gfx: &Rc<Gfx>, alvo: &DesktopWindowTarget, amb: Ambiente) -> Result<Cena> {
        let c = &gfx.compositor;
        let k = amb.escala;
        let (w, h) = (amb.w as f32, amb.h as f32);
        let grade = Grade::abaixo_de(amb.dock.1 as f32 / k, w / k, (h - amb.dock.0 as f32) / k);
        let raiz = c.CreateContainerVisual()?;
        let (fundo, tinta) = (gfx.layer()?, c.CreateSpriteVisual()?);
        for v in [&fundo.visual, &tinta] {
            v.SetSize(Vector2 { X: w, Y: h })?;
            v.SetOpacity(0.0)?;
            raiz.Children()?.InsertAtTop(v)?;
        }
        // Escuro o bastante para o nome branco se ler até sobre uma janela branca.
        let g = c.CreateLinearGradientBrush()?;
        g.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        g.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        for (em, a) in [(0.0, 0.64), (0.35, 0.56), (0.75, 0.58), (1.0, 0.70)] {
            g.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(em, ui_color(NOITE.alpha(a)))?)?;
        }
        tinta.SetBrush(&g)?;

        let conteudo = c.CreateContainerVisual()?;
        conteudo.SetSize(Vector2 { X: w, Y: h })?;
        conteudo.SetCenterPoint(v3(w / 2.0, h / 2.0))?;
        conteudo.SetOpacity(0.0)?;
        let atras = c.CreateContainerVisual()?;
        atras.SetSize(Vector2 { X: w, Y: h })?;
        atras.SetCenterPoint(v3(w / 2.0, h / 2.0))?;
        let faixa = Faixa::nova(gfx, amb, grade)?;
        let moldura = gfx.layer()?;
        moldura.paint(MOLDURA, MOLDURA, k, quadro)?;
        moldura.visual.SetOpacity(0.0)?;
        moldura.visual.SetCenterPoint(v3(MOLDURA * k / 2.0, MOLDURA * k / 2.0))?;
        faixa.raiz.Children()?.InsertAtBottom(&moldura.visual)?;
        let (busca, vazio) = (gfx.layer()?, gfx.layer()?);
        let (lista, realce_achado) = (c.CreateContainerVisual()?, gfx.layer()?);
        realce_achado.visual.SetOpacity(0.0)?;
        lista.Children()?.InsertAtTop(&realce_achado.visual)?;
        let cursor = Caret::new(gfx, amb.destaque.mix(Color::WHITE, 0.35))?;
        let filhos = atras.Children()?;
        filhos.InsertAtTop(&faixa.raiz)?;
        filhos.InsertAtTop(&lista)?;
        for v in [&busca.visual, &cursor.visual, &vazio.visual] {
            filhos.InsertAtTop(v)?;
        }
        let dentro = Dentro::novo(gfx, amb, grade)?;
        let solto = Solto { camada: gfx.layer()?, app: None, pego: (0.0, 0.0) };
        solto.camada.visual.SetOpacity(0.0)?;
        solto.camada.visual.SetCenterPoint(v3(ICONE * k / 2.0, ICONE * k / 2.0))?;
        conteudo.Children()?.InsertAtTop(&atras)?;
        conteudo.Children()?.InsertAtTop(&dentro.raiz)?;
        conteudo.Children()?.InsertAtTop(&solto.camada.visual)?;
        raiz.Children()?.InsertAtTop(&conteudo)?;

        vazio.visual.SetOpacity(0.0)?;
        alvo.SetRoot(&raiz)?;
        Ok(Cena {
            gfx: gfx.clone(),
            amb,
            grade,
            fundo,
            foto: None,
            tinta,
            conteudo,
            atras,
            faixa,
            dentro,
            solto,
            moldura,
            mirado: None,
            busca,
            sobra: Cell::new(0.0),
            cursor,
            vazio,
            avisando_vazio: false,
            lista,
            cartoes: HashMap::new(),
            realce_achado,
            realcado_achado: None,
            saindo: vec![],
            sob_ponteiro: None,
            apertado: None,
        })
    }

    fn px(&self, v: f32) -> f32 {
        (v * self.amb.escala).round()
    }

    /// Sem foto fica só a cor da noite.
    pub fn pintar_fundo(&mut self, foto: Option<Foto>) -> Result<()> {
        self.foto = foto;
        match &self.foto {
            Some(f) => {
                let b = Bitmap::new(f.w, f.h, f.bgra.clone());
                self.fundo.paint(f.w as f32, f.h as f32, 1.0, |p| p.image(&b, p.area(), 0.0, 1.0))?;
            }
            None => self.fundo.paint(1.0, 1.0, 1.0, |p| p.fill(p.area(), 0.0, NOITE))?,
        }
        // `paint` deixa o visual do tamanho da pintura; aqui ela é esticada.
        self.fundo.stretch()?;
        self.fundo.visual.SetSize(Vector2 { X: self.amb.w as f32, Y: self.amb.h as f32 })
    }

    /// Entra vindo de um pouco mais perto e se assenta.
    pub fn entrar(&self) -> Result<()> {
        let m = self.amb.movimento;
        let t = if m.reduced { Duration::ZERO } else { Duration::from_millis(200) };
        self.cursor_em(None)?;
        fade(&self.fundo.visual, None, 1.0, t, Duration::ZERO)?;
        // Uma tela já escura precisa de menos sombra, e as cores dela aparecem.
        let sombra = self.foto.as_ref().map_or(1.0, |f| ((1.0 - 0.46 / f.claro.max(0.01)) / 0.56).clamp(0.5, 1.0));
        fade(&self.tinta, None, sombra, t, Duration::ZERO)?;
        fade(&self.conteudo, None, 1.0, t, Duration::ZERO)?;
        zoom(&self.conteudo, (!t.is_zero()).then_some(1.09), 1.0, t * 3 / 2)
    }
    /// Devolve quando nada mais se vê. O app aberto salta para a frente ao sumir.
    pub fn sair(&self, abriu: Option<&str>) -> Result<Duration> {
        let m = self.amb.movimento;
        let t = if m.reduced { Duration::ZERO } else { Duration::from_millis(170) };
        for v in [&self.fundo.visual, &self.tinta] {
            fade(v, None, 0.0, t, Duration::ZERO)?;
        }
        // O conteúdo vai antes do fundo, para os nomes não ficarem sobre a tela nítida.
        fade(&self.conteudo, None, 0.0, t * 3 / 4, Duration::ZERO)?;
        if !t.is_zero() {
            zoom(&self.conteudo, None, 1.05, t)?;
            if let Some(icone) = abriu.and_then(|id| self.icone_de(id)) {
                scale(&icone.visual, None, 1.35, m.follow(), Duration::ZERO)?;
            }
        }
        Ok(t)
    }
    /// Escondida, nem o cursor pisca.
    pub fn parar(&mut self) -> Result<()> {
        self.apontar(None)?;
        self.apertar(None)?;
        for icone in self.faixa.icones().chain(self.dentro.faixa.icones()).chain(self.cartoes.values().map(|c| &c.icone)) {
            scale(&icone.visual, None, 1.0, None, Duration::ZERO)?;
        }
        self.pintar_fundo(None)?;
        self.dentro.cursor.visual.StopAnimation(h!("Opacity"))?;
        self.cursor.visual.StopAnimation(h!("Opacity"))
    }

    pub fn pintar_busca(&self, m: &Modelo) -> Result<()> {
        let a = self.grade.busca();
        let k = self.amb.escala;
        let campo = self.campo();
        let ate = |i: usize| self.gfx.shared.measure(&m.busca.texto[..i], 15.0, 400, None).0;
        let (largura, cursor, marcado) = (ate(m.busca.texto.len()), ate(m.busca.cursor), m.busca.selecao());
        // Texto comprido só anda quando o cursor sairia do campo.
        let sobra = self.sobra.get().min(cursor).max(cursor - campo.w).clamp(0.0, (largura - campo.w).max(0.0));
        self.sobra.set(sobra);
        self.busca.paint(a.w, a.h, k, |p| {
            let r = p.area();
            p.fill(r, r.h / 2.0, Color::WHITE.alpha(0.13));
            p.stroke(r, r.h / 2.0, 1.0, Color::WHITE.alpha(0.22));
            p.icon('\u{e721}', rect(14.0, 0.0, 20.0, r.h), 15.0, Color::WHITE.alpha(0.78));
            if m.busca.texto.is_empty() {
                p.text(t("Buscar"), campo.offset(5.0, 0.0), texto(15.0, 400, Align::Left, Color::WHITE.alpha(0.66)));
            } else {
                p.clip(campo);
                if !marcado.is_empty() {
                    let x = ate(marcado.start);
                    p.fill(rect(campo.x - sobra + x, 8.0, ate(marcado.end) - x, r.h - 16.0), 4.0, Color::WHITE.alpha(0.28));
                }
                p.text(&m.busca.texto, rect(campo.x - sobra, 0.0, largura + 8.0, r.h), texto(15.0, 400, Align::Left, Color::WHITE));
                p.unclip();
            }
        })?;
        self.busca.visual.SetOffset(v3(self.px(a.x), self.px(a.y)))?;
        self.cursor_em(Some(a.x + campo.x + cursor - sobra + 1.0))
    }
    /// Onde o texto fica dentro da busca.
    fn campo(&self) -> Rect {
        let a = self.grade.busca();
        rect(42.0, 0.0, a.w - 58.0, a.h)
    }
    /// O lugar no texto da busca mais perto de `x`, em pixels lógicos da tela.
    pub fn letra_em(&self, m: &Modelo, x: f32) -> usize {
        let x = x - self.grade.busca().x - self.campo().x + self.sobra.get();
        let n = self.gfx.shared.char_at(&m.busca.texto, 15.0, 400, x);
        m.busca.texto.char_indices().nth(n).map_or(m.busca.texto.len(), |(i, _)| i)
    }
    /// `None` deixa onde está e só volta a piscar.
    fn cursor_em(&self, x: Option<f32>) -> Result<()> {
        let k = self.amb.escala;
        let a = self.grade.busca();
        let x = match x {
            Some(x) => x * k,
            None => self.cursor.visual.Offset()?.X,
        };
        self.cursor.place(rect(x, (a.cy() - 9.0) * k, 1.6 * k, 18.0 * k))
    }

    /// Com achados, a grade cede lugar.
    pub fn medir(&mut self, m: &Modelo) {
        self.grade = self.grade.com_achados(!m.achados.is_empty());
    }
    fn icone_de(&self, id: &str) -> Option<&Layer> {
        self.faixa.icone(id).or_else(|| self.dentro.faixa.icone(id)).or_else(|| self.cartoes.get(id).map(|c| &c.icone))
    }

    /// `nova_lista` se mudou o que há para mostrar, e não só a página ou a escolha.
    pub fn arrumar(&mut self, m: &Modelo, nova_lista: bool, animar: bool) -> Result<()> {
        self.medir(m);
        let v = Vista::nova(self.grade, m.lista.len(), m.pagina, m.escolhido, |p| m.coisa(p));
        self.faixa.arrumar(&v, self.solto.app.as_deref(), nova_lista, animar)?;
        self.arrumar_pasta(m, nova_lista, animar)?;
        self.arrumar_achados(m, animar)?;
        self.sem_nada(m, animar)
    }

    fn arrumar_pasta(&mut self, m: &Modelo, nova_lista: bool, animar: bool) -> Result<()> {
        let mov = self.amb.movimento;
        let k = self.amb.escala;
        let antes = std::mem::replace(&mut self.dentro.aberta, m.aberta.as_ref().map(|a| a.id.clone()));
        let (Some(a), Some(pasta)) = (&m.aberta, m.aberta.as_ref().and_then(|a| m.pastas.uma(&a.id))) else {
            return antes.map_or(Ok(()), |id| self.fechar_pasta(&id, animar));
        };
        let mesma = antes.as_deref() == Some(a.id.as_str());
        let apps: Vec<_> = m.instalados(&a.id).collect();
        let (r, g) = self.grade.pasta(apps.len());
        let (x, y) = (self.px(r.x), self.px(r.y));
        let onde = std::mem::replace(&mut self.dentro.onde, r);
        let d = &mut self.dentro;
        if (onde.w, onde.h) != (r.w, r.h) {
            d.vidro.paint(r.w, r.h, k, |p| {
                let branco = |a| Color::WHITE.alpha(a);
                p.fill_gradient(p.area(), 30.0, &[(0.0, branco(0.17)), (1.0, branco(0.10))], false);
                p.stroke(p.area(), 30.0, 1.0, branco(0.24));
            })?;
            for v in [&d.raiz, &d.faixa.raiz] {
                v.SetSize(Vector2 { X: r.w * k, Y: r.h * k })?;
            }
            d.raiz.SetCenterPoint(v3(r.w * k / 2.0, r.h * k / 2.0))?;
        }
        d.pintar_nome(&self.gfx, k, r.w, &pasta.dados.nome, &a.edicao)?;
        let v = Vista::nova(g, apps.len(), a.pagina, a.escolhido, |p| apps.get(p).map(|i| Coisa::app(i)));
        d.faixa.arrumar(&v, self.solto.app.as_deref(), nova_lista || !mesma, animar && mesma)?;
        if mesma {
            return if onde != r { glide(&d.raiz, x, y, mov.follow().filter(|_| animar)) } else { Ok(()) };
        }
        // Cresce do quadro da pasta até o centro, enquanto a grade recua.
        let de = self.quadro_da_pasta(&a.id).filter(|_| animar);
        let mola = mov.panel().filter(|_| de.is_some());
        let t = if animar { mov.content_in() } else { Duration::ZERO };
        let raiz = &self.dentro.raiz;
        raiz.SetIsVisible(true)?;
        go(raiz, h!("Offset.X"), de.map(|d| d.0), x, mola, Duration::ZERO)?;
        go(raiz, h!("Offset.Y"), de.map(|d| d.1), y, mola, Duration::ZERO)?;
        scale(raiz, de.map(|d| d.2), 1.0, mola, Duration::ZERO)?;
        fade(raiz, (!t.is_zero()).then_some(0.0), 1.0, t, Duration::ZERO)?;
        self.recuar(true, t)
    }
    /// Onde pôr o cartão, e em que tamanho, para ele cobrir o ícone da pasta.
    fn quadro_da_pasta(&self, id: &str) -> Option<(f32, f32, f32)> {
        let (x, y) = self.faixa.lugar_do_icone(id)?;
        let (r, k) = (self.dentro.onde, self.amb.escala);
        let meio = ICONE * k / 2.0;
        Some((x + meio - r.w * k / 2.0, y + meio - r.h * k / 2.0, ICONE / r.w))
    }
    fn fechar_pasta(&mut self, id: &str, animar: bool) -> Result<()> {
        let mov = self.amb.movimento;
        let raiz = &self.dentro.raiz;
        self.dentro.cursor.visual.SetIsVisible(false)?;
        if !animar || mov.reduced {
            raiz.SetIsVisible(false)?;
            return self.recuar(false, Duration::ZERO);
        }
        // Desfeita, não há para onde voltar: some no lugar.
        if let Some((x, y, t)) = self.quadro_da_pasta(id) {
            glide(raiz, x, y, mov.retreat())?;
            scale(raiz, None, t, mov.retreat(), Duration::ZERO)?;
        }
        fade(raiz, None, 0.0, mov.content_in(), Duration::ZERO)?;
        self.recuar(false, mov.content_in() * 3 / 2)
    }
    fn recuar(&self, sim: bool, t: Duration) -> Result<()> {
        fade(&self.atras, None, if sim { 0.0 } else { 1.0 }, t, Duration::ZERO)?;
        zoom(&self.atras, None, if sim && !self.amb.movimento.reduced { 0.94 } else { 1.0 }, t)
    }

    /// Tira o ícone do app do lugar e o põe sob o ponteiro, sem salto.
    pub fn pegar(&mut self, app: &Coisa, ponteiro: (f32, f32)) -> Result<()> {
        self.apontar(None)?;
        self.apertar(None)?;
        let Some((x, y)) = self.lugar_do_app(app.id) else { return Ok(()) };
        let v = &self.solto.camada;
        v.paint(ICONE, ICONE, self.amb.escala, |p| pintar_icone(p, app))?;
        self.solto.pego = (x - ponteiro.0, y - ponteiro.1);
        self.solto.app = Some(app.id.into());
        glide(&v.visual, x, y, None)?;
        fade(&v.visual, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&v.visual, Some(0.96), 1.12, self.amb.movimento.follow(), Duration::ZERO)?;
        self.esconder_icone(app.id, true)
    }
    pub fn levar(&self, ponteiro: (f32, f32)) -> Result<()> {
        let (dx, dy) = self.solto.pego;
        glide(&self.solto.camada.visual, ponteiro.0 + dx, ponteiro.1 + dy, None)
    }
    /// Mostra que soltar agora junta o app com `id`.
    pub fn mirar(&mut self, id: Option<&str>) -> Result<()> {
        if self.mirado.as_deref() == id {
            return Ok(());
        }
        let mola = self.amb.movimento.follow();
        let m = &self.moldura.visual;
        if let Some(antes) = std::mem::replace(&mut self.mirado, id.map(Into::into)) {
            fade(m, None, 0.0, self.amb.movimento.content_out(), Duration::ZERO)?;
            if let Some(i) = self.faixa.icone(&antes) {
                scale(&i.visual, None, 1.0, mola, Duration::ZERO)?;
            }
        }
        let alvo = id.and_then(|id| Some((self.faixa.icone(id)?, self.faixa.lugar_do_icone(id)?, id.starts_with('\0'))));
        let Some((icone, (x, y), pasta)) = alvo else { return scale(&self.solto.camada.visual, None, 1.12, mola, Duration::ZERO) };
        if !pasta {
            let sobra = self.px((MOLDURA - ICONE) / 2.0);
            m.SetOffset(v3(x - sobra, y - sobra))?;
            fade(m, None, 1.0, self.amb.movimento.content_in(), Duration::ZERO)?;
            scale(m, Some(0.8), 1.0, mola, Duration::ZERO)?;
        }
        scale(&icone.visual, None, if pasta { 1.18 } else { 0.72 }, mola, Duration::ZERO)?;
        scale(&self.solto.camada.visual, None, 0.62, mola, Duration::ZERO)
    }
    /// Fora do cartão, a pasta mostra que vai perder o app.
    pub fn sair_do_cartao(&self, sim: bool) -> Result<()> {
        fade(&self.dentro.raiz, None, if sim { 0.45 } else { 1.0 }, self.amb.movimento.content_in(), Duration::ZERO)
    }
    /// Leva o app solto até o lugar dele. Falta chamar `pousar` quando chegar.
    pub fn devolver(&self) -> Result<()> {
        let v = &self.solto.camada.visual;
        let mola = self.amb.movimento.follow();
        match self.solto.app.as_deref().and_then(|id| self.lugar_do_app(id)) {
            Some((x, y)) => {
                glide(v, x, y, mola)?;
                scale(v, None, 1.0, mola, Duration::ZERO)
            }
            None => fade(v, None, 0.0, self.amb.movimento.content_in(), Duration::ZERO),
        }
    }
    /// O app solto entra na pasta e some.
    pub fn engolir(&mut self, pasta: &str) -> Result<()> {
        let mov = self.amb.movimento;
        let v = &self.solto.camada.visual;
        if let Some((x, y)) = self.faixa.lugar_do_icone(pasta) {
            glide(v, x, y, mov.retreat())?;
        }
        scale(v, None, 0.22, mov.retreat(), Duration::ZERO)?;
        fade(v, None, 0.0, mov.content_in() * 3 / 2, Duration::ZERO)?;
        self.solto.app.take().map_or(Ok(()), |id| self.esconder_icone(&id, false))
    }
    /// O ícone de verdade toma o lugar do que foi arrastado.
    pub fn pousar(&mut self) -> Result<()> {
        let Some(id) = self.solto.app.take() else { return Ok(()) };
        self.esconder_icone(&id, false)?;
        fade(&self.solto.camada.visual, None, 0.0, Duration::ZERO, Duration::ZERO)
    }
    fn esconder_icone(&self, id: &str, sim: bool) -> Result<()> {
        self.faixa.esconder_icone(id, sim)?;
        self.dentro.faixa.esconder_icone(id, sim)
    }
    /// O canto do ícone de um app na tela, em pixels.
    fn lugar_do_app(&self, id: &str) -> Option<(f32, f32)> {
        if self.dentro.aberta.is_none() {
            return self.faixa.lugar_do_icone(id);
        }
        let (x, y) = self.dentro.faixa.lugar_do_icone(id)?;
        Some((x + self.px(self.dentro.onde.x), y + self.px(self.dentro.onde.y)))
    }

    fn arrumar_achados(&mut self, m: &Modelo, animar: bool) -> Result<()> {
        let mov = self.amb.movimento;
        let k = self.amb.escala;
        let fora: Vec<String> = self.cartoes.keys().filter(|id| !m.achados.iter().any(|a| a.id == **id)).cloned().collect();
        for c in fora.iter().filter_map(|id| self.cartoes.remove(id)) {
            if animar {
                fade(&c.raiz, None, 0.0, mov.content_out(), Duration::ZERO)?;
                self.saindo.push(c.raiz);
            } else {
                self.lista.Children()?.Remove(&c.raiz)?;
            }
        }
        let onde = m.cartoes(&self.grade);
        // Deslizam juntos para cima ou para baixo; se a ordem mudou, cruzariam uns por cima dos outros.
        let juntos = m.achados.iter().zip(&onde).all(|(a, r)| self.cartoes.get(&a.id).is_none_or(|c| c.onde.x == r.x));
        for (a, &r) in m.achados.iter().zip(&onde) {
            let (x, y) = (self.px(r.x), self.px(r.y));
            if let Some(c) = self.cartoes.get_mut(&a.id) {
                if c.pintado != *a || (c.onde.w, c.onde.h) != (r.w, r.h) {
                    c.pintar(k, r, a)?;
                }
                if c.onde != r {
                    c.onde = r;
                    glide(&c.raiz, x, y, mov.follow().filter(|_| animar && juntos))?;
                }
            } else {
                let mut c = Cartao { raiz: self.gfx.compositor.CreateContainerVisual()?, vidro: self.gfx.layer()?, icone: self.gfx.layer()?, onde: r, pintado: a.clone() };
                c.raiz.Children()?.InsertAtTop(&c.vidro.visual)?;
                c.raiz.Children()?.InsertAtTop(&c.icone.visual)?;
                c.pintar(k, r, a)?;
                c.raiz.SetOffset(v3(x, y))?;
                self.lista.Children()?.InsertAtTop(&c.raiz)?;
                if animar {
                    fade(&c.raiz, Some(0.0), 1.0, mov.content_in(), Duration::ZERO)?;
                }
                self.cartoes.insert(a.id.clone(), c);
            }
        }
        let v = &self.realce_achado.visual;
        let Some(r) = m.achado.and_then(|a| onde.get(a)) else {
            if self.realcado_achado.take().is_some() {
                fade(v, None, 0.0, mov.content_out(), Duration::ZERO)?;
            }
            return Ok(());
        };
        let igual = self.realcado_achado == Some((r.w, r.h));
        if !igual {
            let cor = self.amb.destaque.mix(Color::WHITE, 0.7);
            self.realce_achado.paint(r.w, r.h, k, |p| {
                p.fill(p.area(), CANTO, cor.alpha(0.10));
                p.stroke(p.area(), CANTO, 2.0, cor.alpha(0.70));
            })?;
        }
        glide(v, self.px(r.x), self.px(r.y), mov.follow().filter(|_| animar && igual))?;
        if self.realcado_achado.replace((r.w, r.h)).is_none() {
            fade(v, None, 1.0, mov.content_in(), Duration::ZERO)?;
        }
        Ok(())
    }

    fn sem_nada(&mut self, m: &Modelo, animar: bool) -> Result<()> {
        let v = &self.vazio.visual;
        if std::mem::replace(&mut self.avisando_vazio, m.nada) == m.nada {
            return Ok(());
        }
        if !m.nada {
            return fade(v, None, 0.0, Duration::ZERO, Duration::ZERO);
        }
        let k = self.amb.escala;
        self.vazio.paint(520.0, 40.0, k, |p| p.text("Nada encontrado", p.area(), texto(22.0, 400, Align::Center, Color::WHITE.alpha(0.82))))?;
        v.SetOffset(v3(self.px((self.grade.w - 520.0) / 2.0), self.px(self.grade.h * 0.42)))?;
        fade(v, Some(0.0), 1.0, self.amb.movimento.content_in(), if animar { ANTES_DO_NADA } else { Duration::ZERO })
    }

    /// Solta o que já não se vê nem está ao lado.
    pub fn varrer(&mut self) -> Result<()> {
        for v in self.saindo.drain(..) {
            v.Parent()?.Children()?.Remove(&v)?;
        }
        self.faixa.varrer(false)?;
        let fechada = self.dentro.aberta.is_none();
        if fechada {
            self.dentro.raiz.SetIsVisible(false)?;
        }
        self.dentro.faixa.varrer(fechada)
    }

    pub fn apontar(&mut self, id: Option<&str>) -> Result<()> {
        if self.sob_ponteiro.as_deref() == id {
            return Ok(());
        }
        let antes = std::mem::replace(&mut self.sob_ponteiro, id.map(Into::into));
        self.tamanho(antes)?;
        self.tamanho(self.sob_ponteiro.clone())
    }
    pub fn apertar(&mut self, id: Option<&str>) -> Result<()> {
        let antes = std::mem::replace(&mut self.apertado, id.map(Into::into));
        self.tamanho(antes)?;
        self.tamanho(self.apertado.clone())
    }
    fn tamanho(&self, id: Option<String>) -> Result<()> {
        let Some(icone) = id.as_ref().and_then(|id| self.icone_de(id)) else { return Ok(()) };
        let t = match (self.apertado == id, self.sob_ponteiro == id) {
            (true, _) => 0.92,
            (_, true) => 1.08,
            _ => 1.0,
        };
        scale(&icone.visual, None, t, self.amb.movimento.follow(), Duration::ZERO)
    }

    pub fn ceder(&self, para_frente: bool) -> Result<()> {
        if self.dentro.aberta.is_some() { &self.dentro.faixa } else { &self.faixa }.ceder(para_frente)
    }
}

impl Dentro {
    fn novo(gfx: &Rc<Gfx>, amb: Ambiente, grade: Grade) -> Result<Dentro> {
        let c = &gfx.compositor;
        let (raiz, vidro, nome) = (c.CreateContainerVisual()?, gfx.layer()?, gfx.layer()?);
        let faixa = Faixa::nova(gfx, amb, grade.pasta(1).1)?;
        // As páginas vizinhas ficam para fora do cartão.
        faixa.raiz.SetClip(&c.CreateInsetClip()?)?;
        let cursor = Caret::new(gfx, amb.destaque.mix(Color::WHITE, 0.35))?;
        cursor.visual.SetIsVisible(false)?;
        for v in [&vidro.visual, &nome.visual, &cursor.visual] {
            raiz.Children()?.InsertAtTop(v)?;
        }
        raiz.Children()?.InsertAtTop(&faixa.raiz)?;
        raiz.SetIsVisible(false)?;
        Ok(Dentro { raiz, vidro, nome, pintado: None, cursor, faixa, aberta: None, onde: Rect::default() })
    }
    fn pintar_nome(&mut self, gfx: &Gfx, k: f32, largura: f32, nome: &str, edicao: &Option<Edicao>) -> Result<()> {
        let a = Grade::titulo(largura);
        self.nome.visual.SetOffset(v3((a.x * k).round(), (a.y * k).round()))?;
        let quer = (nome.to_string(), edicao.clone());
        if self.pintado.as_ref() == Some(&quer) {
            return Ok(());
        }
        let campo = rect(16.0, 0.0, a.w - 32.0, a.h);
        let escrito = edicao.as_ref().map_or(nome, |e| &e.texto);
        let ate = |i: usize| gfx.shared.measure(&escrito[..i], 22.0, 600, None).0;
        let w = ate(escrito.len());
        let cursor = edicao.as_ref().map_or(w, |e| ate(e.cursor));
        // Comprido, mostra o fim, a não ser que o cursor esteja antes dele.
        let x = if w > campo.w { (campo.right() - w).max(campo.x - cursor) } else { campo.cx() - w / 2.0 };
        self.nome.paint(a.w, a.h, k, |p| {
            let Some(e) = edicao else {
                return p.text(nome, campo, texto(22.0, 600, Align::Center, Color::WHITE));
            };
            p.fill(p.area(), 12.0, Color::WHITE.alpha(0.13));
            p.stroke(p.area(), 12.0, 1.0, Color::WHITE.alpha(0.26));
            p.clip(campo.inset(-4.0, 0.0));
            let s = e.selecao();
            if !s.is_empty() {
                p.fill(rect(x + ate(s.start) - 3.0, 5.0, ate(s.end) - ate(s.start) + 6.0, a.h - 10.0), 6.0, Color::WHITE.alpha(0.28));
            }
            p.text(escrito, rect(x, 0.0, w + 8.0, a.h), texto(22.0, 600, Align::Left, Color::WHITE));
            p.unclip();
        })?;
        let escreve = edicao.as_ref().is_some_and(|e| e.selecao().is_empty());
        self.cursor.visual.SetIsVisible(escreve)?;
        if escreve {
            self.cursor.place(rect((a.x + x + cursor + 1.0) * k, (a.cy() - 12.0) * k, 1.6 * k, 24.0 * k))?;
        }
        self.pintado = Some(quer);
        Ok(())
    }
}

pub fn texto(size: f32, weight: u16, align: Align, color: Color) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}

impl Cartao {
    fn pintar(&mut self, k: f32, r: Rect, a: &Achado) -> Result<()> {
        let branco = |alfa| Color::WHITE.alpha(alfa);
        let grande = matches!(a.tipo, TipoAchado::Conta | TipoAchado::Timer);
        let lado = if grande { 48.0 } else { ICONE_ACHADO };
        let margem = if grande { 24.0 } else { 14.0 };
        let x = margem + lado + if grande { 20.0 } else { 12.0 };
        self.vidro.paint(r.w, r.h, k, |p| {
            p.fill(p.area(), CANTO, branco(0.08));
            p.stroke(p.area(), CANTO, 1.0, branco(0.16));
            let w = r.w - x - 14.0;
            if grande {
                let cima = if a.tipo == TipoAchado::Conta { format!("{} =", a.detalhe) } else { a.detalhe.clone() };
                let dica = if a.tipo == TipoAchado::Conta { t("Copiar o resultado") } else { t("Iniciar timer") };
                p.text(&cima, rect(x, 14.0, w, 20.0), texto(14.0, 400, Align::Left, branco(0.78)));
                // Uma data por extenso numa tela estreita diminui em vez de perder o fim.
                let tamanho = 34.0 * ((w - 120.0) / p.measure(&a.titulo, 34.0, 600).max(1.0)).clamp(0.5, 1.0);
                p.text(&a.titulo, rect(x, 34.0, w - 120.0, 46.0), texto(tamanho, 600, Align::Left, Color::WHITE));
                p.text(dica, rect(r.w - 164.0, 0.0, 140.0, r.h), texto(12.0, 400, Align::Right, branco(0.60)));
            } else {
                let mut titulo = a.titulo.clone();
                if a.tipo == TipoAchado::Arquivo {
                    let mut curtos = (12..=120).rev().map(|n| doca_tipos::nome_de_arquivo(&a.titulo, n));
                    titulo = curtos.find(|t| p.measure(t, 14.0, 600) <= w).unwrap_or_else(|| doca_tipos::nome_de_arquivo(&a.titulo, 12));
                }
                p.text(&titulo, rect(x, 10.0, w, 20.0), texto(14.0, 600, Align::Left, Color::WHITE));
                p.text(&detalhe(a), rect(x, 30.0, w, 18.0), texto(12.0, 400, Align::Left, branco(0.78)));
            }
        })?;
        self.icone.paint(lado, lado, k, |p| match (a.icone.as_deref().and_then(bitmap), a.tipo) {
            (Some(b), _) => p.image_fit(&b, p.area(), 1.0),
            (None, t) => {
                let (glifo, de, ate) = match t {
                    TipoAchado::Conta => ('\u{e8ef}', rgb(0xffb340), rgb(0xf07f13)),
                    TipoAchado::Timer => ('\u{e916}', rgb(0x38bdf8), rgb(0x0284c7)),
                    TipoAchado::Configuracao => ('\u{e713}', rgb(0x9aa3b2), rgb(0x5d6677)),
                    TipoAchado::Arquivo => ('\u{e8a5}', rgb(0x6fb1ff), rgb(0x2f6fe0)),
                };
                p.fill_gradient(p.area(), lado * 0.24, &[(0.0, de), (1.0, ate)], false);
                p.icon(glifo, p.area(), lado * 0.54, Color::WHITE);
            }
        })?;
        self.icone.visual.SetOffset(v3((margem * k).round(), ((r.h - lado) / 2.0 * k).round()))?;
        self.icone.visual.SetCenterPoint(v3(lado * k / 2.0, lado * k / 2.0))?;
        self.pintado = a.clone();
        Ok(())
    }
}

/// De um arquivo, só a pasta: o nome já está em cima.
fn detalhe(a: &Achado) -> String {
    let pasta = std::path::Path::new(&a.detalhe).parent().filter(|_| a.tipo == TipoAchado::Arquivo);
    pasta.map_or_else(|| a.detalhe.clone(), |p| p.to_string_lossy().into_owned())
}

/// `None` quando os pixels não batem com o tamanho.
pub fn bitmap(i: &Imagem) -> Option<Rc<Bitmap>> {
    let certo = i.largura > 0 && i.altura > 0 && i.bgra.len() as u64 == i.largura as u64 * i.altura as u64 * 4;
    certo.then(|| Bitmap::new(i.largura, i.altura, i.bgra.clone()))
}

pub fn inicial(p: &mut Painter, a: Rect, nome: &str) {
    let r = a.inset(a.w / 24.0, a.w / 24.0);
    let raio = a.w * 0.22;
    let tom = nome.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let cor = |h: u32, s, l| Color::from_hsl(h as f32, s, l);
    p.fill_gradient(r, raio, &[(0.0, cor(tom, 0.62, 0.60)), (1.0, cor(tom + 16, 0.66, 0.42))], false);
    p.stroke(r, raio, 1.0, Color::WHITE.alpha(0.16));
    let letra: String = nome.chars().find(|c| c.is_alphanumeric()).map_or("?".into(), |c| c.to_uppercase().collect());
    p.text(&letra, r, texto(a.w * 0.47, 600, Align::Center, Color::WHITE));
}
