//! O que se vê: fundo, busca, ícones, achados, realces e pontinhos. O compositor anima; aqui só se pinta o que mudou.
use crate::ambiente::Ambiente;
use crate::fundo::Foto;
use crate::grade::{Grade, ICONE};
use crate::modelo::Modelo;
use doca_tipos::{Achado, Imagem, ItemLaunchpad, TipoAchado};
use smooth_compose::glass::{ease, fade, scale, span, ui_color, zoom};
use smooth_compose::parts::{glide, Caret};
use smooth_compose::{Align, Bitmap, Gfx, Layer, Painter, TextStyle};
use smooth_motion::Spring;
use smooth_shapes::color::{rgb, Color};
use smooth_shapes::{rect, Rect};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

const NOME: (f32, f32) = (134.0, 20.0);
/// Lado do ícone de um achado.
const ICONE_ACHADO: f32 = 34.0;
/// Uma busca pela metade, como "2+", ainda não acha nada; o aviso espera a pessoa parar.
const ANTES_DO_NADA: Duration = Duration::from_millis(350);
const CANTO: f32 = 16.0;
const NOITE: Color = rgb(0x0b0d14);

fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// Um ícone com o nome embaixo.
struct Celula {
    raiz: ContainerVisual,
    icone: Layer,
    nome: Layer,
    /// Em pixels da faixa.
    onde: (f32, f32),
    posicao: usize,
    pintado: (String, Option<Arc<Imagem>>),
}

/// Um achado: o vidro com os textos, e o ícone por cima, que cresce sob o ponteiro.
struct Cartao {
    raiz: ContainerVisual,
    vidro: Layer,
    icone: Layer,
    onde: Rect,
    pintado: Achado,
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
    faixa: ContainerVisual,
    busca: Layer,
    cursor: Caret,
    realce: Layer,
    /// Onde o realce está, em posições da lista.
    realcado: Option<usize>,
    pontos: Layer,
    ponto: Layer,
    paginas: usize,
    /// Se `pontos` foi pintado para a grade com achados.
    pontos_altos: bool,
    vazio: Layer,
    avisando_vazio: bool,
    lista: ContainerVisual,
    cartoes: HashMap<String, Cartao>,
    realce_achado: Layer,
    /// O tamanho com que o realce dos achados está à vista.
    realcado_achado: Option<(f32, f32)>,
    celulas: HashMap<String, Celula>,
    /// Sumindo; vão embora na próxima `varrer`.
    saindo: Vec<ContainerVisual>,
    pub sob_ponteiro: Option<String>,
    apertado: Option<String>,
    pagina: usize,
}

impl Cena {
    pub fn nova(gfx: &Rc<Gfx>, alvo: &DesktopWindowTarget, amb: Ambiente) -> Result<Cena> {
        let c = &gfx.compositor;
        let k = amb.escala;
        let (w, h) = (amb.w as f32, amb.h as f32);
        let grade = Grade::nova(w / k, h / k);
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
        let faixa = c.CreateContainerVisual()?;
        let realce = gfx.layer()?;
        realce.visual.SetOpacity(0.0)?;
        faixa.Children()?.InsertAtTop(&realce.visual)?;
        let (busca, pontos, ponto, vazio) = (gfx.layer()?, gfx.layer()?, gfx.layer()?, gfx.layer()?);
        let (lista, realce_achado) = (c.CreateContainerVisual()?, gfx.layer()?);
        realce_achado.visual.SetOpacity(0.0)?;
        lista.Children()?.InsertAtTop(&realce_achado.visual)?;
        let cursor = Caret::new(gfx, amb.destaque.mix(Color::WHITE, 0.35))?;
        let filhos = conteudo.Children()?;
        filhos.InsertAtTop(&faixa)?;
        filhos.InsertAtTop(&lista)?;
        for v in [&busca.visual, &cursor.visual, &pontos.visual, &ponto.visual, &vazio.visual] {
            filhos.InsertAtTop(v)?;
        }
        raiz.Children()?.InsertAtTop(&conteudo)?;

        let a = grade.caixa(0);
        realce.paint(a.w, a.h, k, |p| {
            let r = p.area();
            p.fill(r, 20.0, amb.destaque.mix(Color::WHITE, 0.7).alpha(0.17));
            p.stroke(r, 20.0, 1.0, Color::WHITE.alpha(0.20));
        })?;
        ponto.paint(8.0, 8.0, k, |p| p.circle(4.0, 4.0, 4.0, Color::WHITE.alpha(0.95)))?;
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
            faixa,
            busca,
            cursor,
            realce,
            realcado: None,
            pontos,
            ponto,
            paginas: 0,
            pontos_altos: false,
            vazio,
            avisando_vazio: false,
            lista,
            cartoes: HashMap::new(),
            realce_achado,
            realcado_achado: None,
            celulas: HashMap::new(),
            saindo: vec![],
            sob_ponteiro: None,
            apertado: None,
            pagina: 0,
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
        for icone in self.celulas.values().map(|c| &c.icone).chain(self.cartoes.values().map(|c| &c.icone)) {
            scale(&icone.visual, None, 1.0, None, Duration::ZERO)?;
        }
        self.pintar_fundo(None)?;
        self.cursor.visual.StopAnimation(h!("Opacity"))
    }

    pub fn pintar_busca(&self, m: &Modelo) -> Result<()> {
        let a = self.grade.busca();
        let k = self.amb.escala;
        let campo = rect(42.0, 0.0, a.w - 58.0, a.h);
        let largura = self.gfx.shared.measure(&m.busca, 15.0, 400, None).0;
        self.busca.paint(a.w, a.h, k, |p| {
            let r = p.area();
            p.fill(r, r.h / 2.0, Color::WHITE.alpha(0.13));
            p.stroke(r, r.h / 2.0, 1.0, Color::WHITE.alpha(0.22));
            p.icon('\u{e721}', rect(14.0, 0.0, 20.0, r.h), 15.0, Color::WHITE.alpha(0.78));
            if m.busca.is_empty() {
                p.text("Buscar", campo.offset(5.0, 0.0), texto(15.0, 400, Align::Left, Color::WHITE.alpha(0.66)));
            } else {
                // Texto comprido mostra o fim, onde se está digitando.
                let sobra = (largura - campo.w).max(0.0);
                p.clip(campo);
                p.text(&m.busca, rect(campo.x - sobra, 0.0, largura + 8.0, r.h), texto(15.0, 400, Align::Left, Color::WHITE));
                p.unclip();
            }
        })?;
        self.busca.visual.SetOffset(v3(self.px(a.x), self.px(a.y)))?;
        self.cursor_em(Some(a.x + campo.x + largura.min(campo.w) + 1.0))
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
        self.celulas.get(id).map(|c| &c.icone).or_else(|| self.cartoes.get(id).map(|c| &c.icone))
    }

    /// Onde fica uma posição da lista, em pixels da faixa.
    fn lugar(&self, posicao: usize) -> (f32, f32) {
        let n = self.grade.por_pagina();
        let a = self.grade.caixa(posicao % n);
        ((posicao / n) as f32 * self.amb.w as f32 + self.px(a.x), self.px(a.y))
    }

    /// Deixa prontas a página atual e as vizinhas. `nova_lista` tira o que saiu da busca e leva o resto ao
    /// novo lugar; sem ela o que ficou longe continua até `varrer`, porque ainda pode estar passando.
    pub fn arrumar(&mut self, m: &Modelo, nova_lista: bool, animar: bool) -> Result<()> {
        self.medir(m);
        let n = self.grade.por_pagina();
        let vivas = m.pagina.saturating_sub(1) * n..((m.pagina + 2) * n).min(m.lista.len());
        let mov = self.amb.movimento;
        let mola = mov.follow().filter(|_| animar && self.pagina == m.pagina);
        if nova_lista {
            let ficam: HashMap<&str, usize> = vivas.clone().filter_map(|p| Some((m.item(p)?.app.id.as_str(), p))).collect();
            // Quem sai desta página some onde está; no lugar novo, fora da vista, nasce outra.
            let some = |id: &str, c: &Celula| ficam.get(id).is_none_or(|p| animar && c.pagina(self.amb) == self.pagina && p / n != m.pagina);
            let fora: Vec<String> = self.celulas.iter().filter(|(id, c)| some(id, c)).map(|(id, _)| id.clone()).collect();
            for c in fora.iter().filter_map(|id| self.celulas.remove(id)) {
                if animar && c.pagina(self.amb) == self.pagina {
                    fade(&c.raiz, None, 0.0, mov.content_out(), Duration::ZERO)?;
                    self.saindo.push(c.raiz);
                } else {
                    self.faixa.Children()?.Remove(&c.raiz)?;
                }
            }
        }
        for p in vivas {
            let Some(item) = m.item(p) else { continue };
            let (x, y) = self.lugar(p);
            if let Some(c) = self.celulas.get_mut(&item.app.id) {
                c.pintar(self.amb.escala, item)?;
                c.posicao = p;
                if c.onde != (x, y) {
                    let perto = c.pagina(self.amb) == m.pagina && p / n == m.pagina;
                    c.onde = (x, y);
                    glide(&c.raiz, x, y, mola.filter(|_| perto))?;
                }
            } else {
                let c = self.celula(p, (x, y), item)?;
                c.raiz.SetOffset(v3(x, y))?;
                self.faixa.Children()?.InsertAtTop(&c.raiz)?;
                if animar && nova_lista && p / n == m.pagina {
                    fade(&c.raiz, Some(0.0), 1.0, mov.content_in(), Duration::ZERO)?;
                }
                self.celulas.insert(item.app.id.clone(), c);
            }
        }
        self.virar(m, animar && !nova_lista)?;
        self.realcar(m, animar)?;
        self.pontinhos(m, animar)?;
        self.arrumar_achados(m, animar)?;
        self.sem_nada(m, animar)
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

    fn celula(&self, posicao: usize, onde: (f32, f32), item: &ItemLaunchpad) -> Result<Celula> {
        let raiz = self.gfx.compositor.CreateContainerVisual()?;
        let (icone, nome) = (self.gfx.layer()?, self.gfx.layer()?);
        let a = self.grade.caixa(0);
        let lado = self.px(ICONE);
        icone.visual.SetOffset(v3(((a.w * self.amb.escala - lado) / 2.0).round(), self.px(14.0)))?;
        icone.visual.SetCenterPoint(v3(lado / 2.0, lado / 2.0))?;
        nome.visual.SetOffset(v3(self.px((a.w - NOME.0) / 2.0), self.px(96.0)))?;
        raiz.Children()?.InsertAtTop(&icone.visual)?;
        raiz.Children()?.InsertAtTop(&nome.visual)?;
        let mut c = Celula { raiz, icone, nome, onde, posicao, pintado: Default::default() };
        c.pintar_nome(self.amb.escala, item)?;
        c.pintar_icone(self.amb.escala, item)?;
        Ok(c)
    }

    fn virar(&mut self, m: &Modelo, animar: bool) -> Result<()> {
        if self.pagina == m.pagina {
            return Ok(());
        }
        self.pagina = m.pagina;
        let x = -(m.pagina as f32) * self.amb.w as f32;
        glide(&self.faixa, x, 0.0, pagina_mola(self.amb).filter(|_| animar))
    }
    fn realcar(&mut self, m: &Modelo, animar: bool) -> Result<()> {
        let mov = self.amb.movimento;
        let v = &self.realce.visual;
        match m.escolhido {
            Some(p) => {
                let (x, y) = self.lugar(p);
                glide(v, x, y, mov.follow().filter(|_| animar && self.realcado.is_some()))?;
                if self.realcado.is_none() {
                    fade(v, None, 1.0, mov.content_in(), Duration::ZERO)?;
                }
            }
            None if self.realcado.is_some() => fade(v, None, 0.0, mov.content_out(), Duration::ZERO)?,
            None => {}
        }
        self.realcado = m.escolhido;
        Ok(())
    }
    fn pontinhos(&mut self, m: &Modelo, animar: bool) -> Result<()> {
        let n = self.grade.paginas(m.lista.len());
        let altos = !m.achados.is_empty();
        let mudou = (self.paginas, self.pontos_altos) != (n, altos);
        let (a, b) = (self.grade.ponto(0, n), self.grade.ponto(m.pagina, n));
        if mudou {
            (self.paginas, self.pontos_altos) = (n, altos);
            self.pontos.paint(a.w * n as f32, a.h, self.amb.escala, |p| {
                for i in 0..n {
                    p.circle((i as f32 + 0.5) * a.w, a.h / 2.0, 3.5, Color::WHITE.alpha(0.34));
                }
            })?;
            self.pontos.visual.SetOffset(v3(self.px(a.x), self.px(a.y)))?;
        }
        for v in [&self.pontos.visual, &self.ponto.visual] {
            v.SetIsVisible(n > 1)?;
        }
        glide(&self.ponto.visual, self.px(b.cx() - 4.0), self.px(b.cy() - 4.0), self.amb.movimento.follow().filter(|_| animar && !mudou))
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
        let filhos = self.faixa.Children()?;
        let n = self.grade.por_pagina();
        let pagina = self.pagina;
        let longe: Vec<String> = self.celulas.iter().filter(|(_, c)| (c.posicao / n).abs_diff(pagina) > 1).map(|(id, _)| id.clone()).collect();
        for c in longe.iter().filter_map(|id| self.celulas.remove(id)) {
            filhos.Remove(&c.raiz)?;
        }
        Ok(())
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

    /// Na primeira ou na última página a faixa cede um pouco e volta.
    pub fn ceder(&self, para_frente: bool) -> Result<()> {
        if self.amb.movimento.reduced {
            return Ok(());
        }
        let c = &self.gfx.compositor;
        let x = -(self.pagina as f32) * self.amb.w as f32;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(0.3, x + self.px(if para_frente { -36.0 } else { 36.0 }), &ease(c)?)?;
        a.InsertKeyFrameWithEasingFunction(1.0, x, &ease(c)?)?;
        a.SetDuration(span(Duration::from_millis(420)))?;
        self.faixa.StartAnimation(h!("Offset.X"), &a)
    }
}

fn pagina_mola(amb: Ambiente) -> Option<Spring> {
    // Sem passar do ponto: numa tela inteira, o ricochete mostraria a página ao lado.
    amb.movimento.retreat()
}

fn texto(size: f32, weight: u16, align: Align, color: Color) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}

impl Celula {
    fn pagina(&self, amb: Ambiente) -> usize {
        (self.onde.0 / amb.w as f32) as usize
    }
    fn pintar(&mut self, k: f32, item: &ItemLaunchpad) -> Result<()> {
        let nome = self.pintado.0 != item.app.nome;
        let igual = match (&self.pintado.1, &item.icone) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => !nome,
            _ => false,
        };
        if nome {
            self.pintar_nome(k, item)?;
        }
        if !igual {
            self.pintar_icone(k, item)?;
        }
        Ok(())
    }
    fn pintar_nome(&mut self, k: f32, item: &ItemLaunchpad) -> Result<()> {
        self.nome.paint(NOME.0, NOME.1, k, |p| {
            let t = |c| texto(13.0, 500, Align::Center, c);
            p.text(&item.app.nome, p.area().offset(0.0, 1.0), t(Color::BLACK.alpha(0.45)));
            p.text(&item.app.nome, p.area(), t(Color::WHITE));
        })?;
        self.pintado.0 = item.app.nome.clone();
        Ok(())
    }
    fn pintar_icone(&mut self, k: f32, item: &ItemLaunchpad) -> Result<()> {
        self.icone.paint(ICONE, ICONE, k, |p| match item.icone.as_deref().and_then(bitmap) {
            Some(b) => p.image_fit(&b, p.area(), 1.0),
            None => inicial(p, &item.app.nome),
        })?;
        self.pintado.1 = item.icone.clone();
        Ok(())
    }
}

impl Cartao {
    fn pintar(&mut self, k: f32, r: Rect, a: &Achado) -> Result<()> {
        let branco = |alfa| Color::WHITE.alpha(alfa);
        let conta = a.tipo == TipoAchado::Conta;
        let lado = if conta { 48.0 } else { ICONE_ACHADO };
        let margem = if conta { 24.0 } else { 14.0 };
        let x = margem + lado + if conta { 20.0 } else { 12.0 };
        self.vidro.paint(r.w, r.h, k, |p| {
            p.fill(p.area(), CANTO, branco(0.08));
            p.stroke(p.area(), CANTO, 1.0, branco(0.16));
            let w = r.w - x - 14.0;
            if conta {
                p.text(&format!("{} =", a.detalhe), rect(x, 14.0, w, 20.0), texto(14.0, 400, Align::Left, branco(0.78)));
                p.text(&a.titulo, rect(x, 34.0, w - 120.0, 46.0), texto(34.0, 600, Align::Left, Color::WHITE));
                p.text("Copiar o resultado", rect(r.w - 164.0, 0.0, 140.0, r.h), texto(12.0, 400, Align::Right, branco(0.60)));
            } else {
                p.text(&a.titulo, rect(x, 10.0, w, 20.0), texto(14.0, 600, Align::Left, Color::WHITE));
                p.text(&detalhe(a), rect(x, 30.0, w, 18.0), texto(12.0, 400, Align::Left, branco(0.78)));
            }
        })?;
        self.icone.paint(lado, lado, k, |p| match (a.icone.as_deref().and_then(bitmap), a.tipo) {
            (Some(b), _) => p.image_fit(&b, p.area(), 1.0),
            (None, t) => {
                let (glifo, de, ate) = match t {
                    TipoAchado::Conta => ('\u{e8ef}', rgb(0xffb340), rgb(0xf07f13)),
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
fn bitmap(i: &Imagem) -> Option<Rc<Bitmap>> {
    let certo = i.largura > 0 && i.altura > 0 && i.bgra.len() as u64 == i.largura as u64 * i.altura as u64 * 4;
    certo.then(|| Bitmap::new(i.largura, i.altura, i.bgra.clone()))
}

fn inicial(p: &mut Painter, nome: &str) {
    let r: Rect = p.area().inset(3.0, 3.0);
    let tom = nome.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let cor = |h: u32, s, l| Color::from_hsl(h as f32, s, l);
    p.fill_gradient(r, 16.0, &[(0.0, cor(tom, 0.62, 0.60)), (1.0, cor(tom + 16, 0.66, 0.42))], false);
    p.stroke(r, 16.0, 1.0, Color::WHITE.alpha(0.16));
    let letra: String = nome.chars().find(|c| c.is_alphanumeric()).map_or("?".into(), |c| c.to_uppercase().collect());
    p.text(&letra, r, texto(34.0, 600, Align::Center, Color::WHITE));
}
