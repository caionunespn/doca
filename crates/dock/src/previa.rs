//! O cartão com as janelas do app sob o ponteiro. As miniaturas são do Windows e ficam por cima de tudo;
//! aqui se diz onde. Por isso o cartão não cresce nem sobe ao abrir: elas não acompanhariam.
use crate::cena::{Ambiente, Medidas, SEGUE};
use crate::conta;
use crate::lado;
use crate::pintura;
use crate::vidro::Vidro;
use doca_tipos::{ItemDock, Janela, Lado};
use smooth_compose::glass::{fade, go};
use smooth_compose::parts::Frame;
use smooth_compose::{Align, Gfx, GlassStyle, Layer, TextStyle};
use smooth_motion::Motion;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::{CompositionPropertySet, ContainerVisual};
use windows_numerics::Vector3;

const BORDA: f32 = 7.0;
const RECUO: f32 = 6.0;
const TITULO: f32 = 28.0;
const XIS: f32 = 20.0;
/// O maior lugar de uma miniatura, e a menor largura que ainda deixa ler o título.
const MAIOR: (f32, f32) = (236.0, 132.0);
const MENOR: f32 = 128.0;
pub const CANTO: f32 = 6.0;

#[derive(Clone, PartialEq)]
pub struct Mini {
    pub janela: Janela,
    pub titulo: String,
    /// `None` quando não há miniatura, como nas minimizadas.
    pub tamanho: Option<(f32, f32)>,
}

pub struct Previa {
    vidro: Vidro,
    camada: Layer,
    /// Põe de pé o que está no cartão; dentro dele as contas são as da tela.
    pe: ContainerVisual,
    realce: Frame,
    xis: Layer,
    p: Palette,
    /// O app de quem são as janelas; `None` com o cartão fechado.
    pub dona: Option<String>,
    minis: Vec<Mini>,
    /// Na janela da dock.
    pub ret: Rect,
    /// A partir do canto do cartão, como se vê na tela.
    celulas: Vec<Rect>,
    sob: Option<(Janela, bool)>,
    lado: Lado,
}

impl Previa {
    pub fn nova(gfx: &Rc<Gfx>, m: &Medidas, amb: &Ambiente, lente: &CompositionPropertySet, estilo: &GlassStyle, p: Palette) -> Result<Previa> {
        let vidro = Vidro::novo(gfx, (m.largura, m.altura), amb.altura as f32, "0", "l.t", ["g.x", "g.y", "g.w", "g.h"], lente, estilo, &p)?;
        vidro.props.InsertScalar(h!("r"), amb.canto(18.0, 100.0))?;
        vidro.raiz.SetOpacity(0.0)?;
        let realce = Frame::new(gfx, (m.largura, m.altura), 0.0, p.text.alpha(0.11))?;
        let (camada, xis) = (gfx.layer()?, gfx.layer()?);
        xis.visual.SetOpacity(0.0)?;
        let pe = gfx.compositor.CreateContainerVisual()?;
        pe.Children()?.InsertAtTop(&realce.visual)?;
        for l in [&camada, &xis] {
            pe.Children()?.InsertAtTop(&l.visual)?;
        }
        vidro.conteudo.Children()?.InsertAtTop(&pe)?;
        Ok(Previa { vidro, camada, pe, realce, xis, p, dona: None, minis: vec![], ret: Rect::default(), celulas: vec![], sob: None, lado: amb.lado })
    }
    pub fn raiz(&self) -> &windows::UI::Composition::ContainerVisual {
        &self.vidro.raiz
    }
    pub fn tingir(&mut self, c: &windows::UI::Composition::Compositor, p: Palette) -> Result<()> {
        self.p = p;
        self.vidro.tingir(c, &p)
    }

    /// Mostra as janelas de `item` com a base do cartão em `base`. Devolve o lugar de cada miniatura, ou
    /// `None` se nada mudou.
    pub fn abre(&mut self, m: &Medidas, amb: &Ambiente, mov: &Motion, (centro, base): (f32, f32), item: &ItemDock, minis: Vec<Mini>) -> Result<Option<Vec<(isize, Rect)>>> {
        let k = amb.escala;
        let q = |v: f32| (v * k).round();
        let (borda, recuo, titulo) = (q(BORDA), q(RECUO), q(TITULO));
        let n = minis.len() as f32;
        let tamanhos: Vec<_> = minis.iter().map(|m| m.tamanho).collect();
        if amb.em_pe() {
            return self.abre_em_pe(m, amb, mov, (centro, base), item, minis);
        }
        let livre = m.largura - 2.0 * (m.folga + borda) - 2.0 * recuo * n;
        let (larguras, alta) = conta::miniaturas(&tamanhos, livre, (q(MAIOR.0), q(MAIOR.1)), q(MENOR));
        let (w, h) = (2.0 * borda + larguras.iter().sum::<f32>() + 2.0 * recuo * n, 2.0 * borda + titulo + alta + recuo);
        let x = (centro - w / 2.0).round().min(m.largura - m.folga - w).max(m.folga);
        let ret = rect(x, (base - h).round(), w, h);
        if self.dona.as_ref() == Some(&item.app.id) && self.minis == minis && self.ret == ret {
            return Ok(None);
        }
        let mut cx = borda;
        let celulas = larguras
            .iter()
            .map(|l| {
                let c = rect(cx, borda, l + 2.0 * recuo, titulo + alta + recuo);
                cx += c.w;
                c
            })
            .collect();
        self.mostra(amb, mov, ret, celulas, item, minis).map(Some)
    }

    /// Uma miniatura embaixo da outra, todas da mesma largura.
    fn abre_em_pe(&mut self, m: &Medidas, amb: &Ambiente, mov: &Motion, (centro, base): (f32, f32), item: &ItemDock, minis: Vec<Mini>) -> Result<Option<Vec<(isize, Rect)>>> {
        let k = amb.escala;
        let q = |v: f32| (v * k).round();
        let (borda, recuo, titulo) = (q(BORDA), q(RECUO), q(TITULO));
        let n = minis.len() as f32;
        let livre = m.largura - 2.0 * (m.folga + borda) - (titulo + recuo) * n;
        let tamanhos: Vec<_> = minis.iter().map(|m| m.tamanho.map(|(w, h)| (h, w))).collect();
        // A mesma conta das deitadas, com altura no lugar de largura.
        let (altas, larga) = conta::miniaturas(&tamanhos, livre, (q(MAIOR.1), q(MAIOR.0) * 0.8), q(80.0));
        let (cw, ch) = (2.0 * borda + larga + 2.0 * recuo, 2.0 * borda + altas.iter().sum::<f32>() + (titulo + recuo) * n);
        let x = (centro - ch / 2.0).round().min(m.largura - m.folga - ch).max(m.folga);
        let ret = rect(x, (base - cw).round(), ch, cw);
        if self.dona.as_ref() == Some(&item.app.id) && self.minis == minis && self.ret == ret {
            return Ok(None);
        }
        let mut cy = borda;
        let celulas = altas
            .iter()
            .map(|a| {
                let c = rect(borda, cy, larga + 2.0 * recuo, titulo + a + recuo);
                cy += c.h;
                c
            })
            .collect();
        self.mostra(amb, mov, ret, celulas, item, minis).map(Some)
    }

    /// Pinta o cartão em `ret` da cena com estas células, que são da tela, e devolve o lugar das miniaturas na cena.
    fn mostra(&mut self, amb: &Ambiente, mov: &Motion, ret: Rect, celulas: Vec<Rect>, item: &ItemDock, minis: Vec<Mini>) -> Result<Vec<(isize, Rect)>> {
        let k = amb.escala;
        let q = |v: f32| (v * k).round();
        let (recuo, titulo) = (q(RECUO), q(TITULO));
        let aberta = self.dona.is_some();
        (self.lado, self.celulas) = (amb.lado, celulas);
        self.pe.SetTransformMatrix(lado::desvira(amb.lado, ret.h))?;
        let (w, h) = if amb.em_pe() { (ret.h, ret.w) } else { (ret.w, ret.h) };
        let lugar = |c: &Rect| rect(c.x + recuo, c.y + titulo, c.w - 2.0 * recuo, c.h - titulo - recuo);
        self.camada.paint(w / k, h / k, k, |q| {
            for (c, m) in self.celulas.iter().zip(&minis) {
                let a = c.scale(1.0 / k);
                let nome = if m.titulo.trim().is_empty() { &item.app.nome } else { m.titulo.trim() };
                q.text(nome, rect(a.x + RECUO + 3.0, a.y, a.w - 2.0 * RECUO - XIS - 5.0, TITULO), TextStyle { size: 12.0, weight: 500, align: Align::Left, color: self.p.text, wrap: false });
                if m.tamanho.is_none() {
                    let b = lugar(c).scale(1.0 / k);
                    q.fill(b, CANTO, self.p.text.alpha(0.07));
                    let l = 48f32.min(b.h * 0.7).min(b.w * 0.7);
                    q.inner(b.center(l, l), |q| pintura::icone(q, &item.app, item.icone.as_deref(), amb.escuro));
                }
            }
        })?;
        let mola = (aberta && !mov.reduced).then_some(SEGUE);
        for (n, v) in [(h!("x"), ret.x), (h!("y"), ret.y), (h!("w"), ret.w), (h!("h"), ret.h)] {
            go(&self.vidro.props, n, None, v, mola, Duration::ZERO)?;
        }
        if !aberta {
            fade(&self.vidro.raiz, None, 1.0, mov.content_out(), Duration::ZERO)?;
        }
        let lugares = self.celulas.iter().zip(&minis).filter(|(_, m)| m.tamanho.is_some()).map(|(c, m)| (m.janela, lado::da_tela(amb.lado, ret.h, lugar(c)).offset(ret.x, ret.y))).collect();
        (self.dona, self.minis, self.ret) = (Some(item.app.id.clone()), minis, ret);
        // As células mudaram de lugar embaixo do realce.
        self.sob = None;
        self.realce.hide(Duration::ZERO)?;
        self.xis.visual.SetOpacity(0.0)?;
        fade(&self.xis.visual, None, 0.0, Duration::ZERO, Duration::ZERO)?;
        Ok(lugares)
    }

    /// Devolve se estava aberto.
    pub fn fecha(&mut self, mov: &Motion) -> Result<bool> {
        let estava = self.dona.take().is_some();
        if estava {
            self.minis.clear();
            self.aponta(None, 1.0, mov)?;
            fade(&self.vidro.raiz, None, 0.0, mov.content_out(), Duration::ZERO)?;
        }
        Ok(estava)
    }

    fn xis_em(c: &Rect, k: f32) -> Rect {
        let l = (XIS * k).round();
        rect(c.right() - (RECUO * k).round() - l, c.y + ((TITULO * k - l) / 2.0).round(), l, l)
    }

    /// O tamanho da janela, se há miniatura dela no cartão.
    pub fn tem(&self, j: Janela) -> bool {
        self.minis.iter().any(|m| m.janela == j && m.tamanho.is_some())
    }

    /// A janela sob o ponto, e se é no X dela; `Some(None)` na borda do cartão, `None` fora dele.
    pub fn em(&self, x: f32, y: f32, k: f32) -> Option<Option<(Janela, bool)>> {
        if self.dona.is_none() || !self.ret.contains(x, y) {
            return None;
        }
        let p = lado::para_tela(self.lado, self.ret.h, rect(x - self.ret.x, y - self.ret.y, 0.0, 0.0));
        let (x, y) = (p.x, p.y);
        let i = self.celulas.iter().position(|c| c.contains(x, y));
        Some(i.map(|i| (self.minis[i].janela, Self::xis_em(&self.celulas[i], k).contains(x, y))))
    }

    pub fn aponta(&mut self, sob: Option<(Janela, bool)>, k: f32, mov: &Motion) -> Result<()> {
        // Quem pede pode ainda não saber que a janela fechou.
        let sob = sob.filter(|(j, _)| self.minis.iter().any(|m| m.janela == *j));
        if self.sob == sob {
            return Ok(());
        }
        let era = std::mem::replace(&mut self.sob, sob);
        let lugar = sob.and_then(|(j, no_x)| Some((self.celulas[self.minis.iter().position(|m| m.janela == j)?], no_x)));
        let Some((c, no_x)) = lugar else {
            self.realce.hide(mov.content_out())?;
            return fade(&self.xis.visual, None, 0.0, mov.content_out(), Duration::ZERO);
        };
        self.realce.go(c, 12.0 * k, mov.follow(), mov.content_out())?;
        let r = Self::xis_em(&c, k);
        self.xis.paint(r.w / k, r.h / k, k, |q| {
            let a = q.area();
            q.circle(a.cx(), a.cy(), a.w / 2.0, if no_x { Color { r: 0.86, g: 0.22, b: 0.2, a: 1.0 } } else { self.p.text.alpha(0.12) });
            q.icon('\u{E711}', a, 8.5, if no_x { Color::WHITE } else { self.p.text });
        })?;
        self.xis.visual.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
        if era.is_none() {
            fade(&self.xis.visual, None, 1.0, mov.content_out(), Duration::ZERO)?;
        }
        Ok(())
    }
    pub fn aperta(&self, sim: bool, k: f32, mov: &Motion) -> Result<()> {
        self.realce.squeeze(if sim { 2.5 * k } else { 0.0 }, mov.feedback())
    }
}
