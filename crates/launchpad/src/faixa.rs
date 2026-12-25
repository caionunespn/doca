//! Uma grade de ícones que se vira por páginas, com realce e pontinhos: a da tela e a de dentro de uma pasta.
use crate::ambiente::Ambiente;
use crate::cena::{bitmap, inicial, texto, v3};
use crate::grade::{Grade, ICONE};
use crate::modelo::Coisa;
use doca_tipos::Imagem;
use smooth_compose::glass::{ease, fade, span};
use smooth_compose::parts::glide;
use smooth_compose::{Align, Gfx, Layer, Painter};
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;

const NOME: (f32, f32) = (134.0, 20.0);
/// O nome de um app que está sendo arrastado.
const NOME_LONGE: f32 = 0.35;

/// O que a faixa deve mostrar: a página, as vizinhas e a escolha.
pub struct Vista<'a> {
    pub grade: Grade,
    total: usize,
    pagina: usize,
    escolhido: Option<usize>,
    coisas: Vec<(usize, Coisa<'a>)>,
}

impl<'a> Vista<'a> {
    pub fn nova(grade: Grade, total: usize, pagina: usize, escolhido: Option<usize>, coisa: impl Fn(usize) -> Option<Coisa<'a>>) -> Vista<'a> {
        let n = grade.por_pagina();
        let vivas = pagina.saturating_sub(1) * n..((pagina + 2) * n).min(total);
        Vista { grade, total, pagina, escolhido, coisas: vivas.filter_map(|p| Some((p, coisa(p)?))).collect() }
    }
}

/// Um ícone com o nome embaixo.
struct Celula {
    raiz: ContainerVisual,
    icone: Layer,
    nome: Layer,
    /// Em pixels do trilho.
    onde: (f32, f32),
    posicao: usize,
    pintado: String,
    icones: Vec<(String, Option<Arc<Imagem>>)>,
}

pub struct Faixa {
    gfx: Rc<Gfx>,
    amb: Ambiente,
    pub raiz: ContainerVisual,
    /// O que desliza ao virar a página.
    pub trilho: ContainerVisual,
    realce: Layer,
    /// Onde o realce está, em posições da lista.
    realcado: Option<usize>,
    pontos: Layer,
    ponto: Layer,
    /// Quantos pontinhos estão pintados, e onde.
    pontinhos: (usize, Rect),
    celulas: HashMap<String, Celula>,
    /// Sumindo; vão embora na próxima `varrer`.
    saindo: Vec<ContainerVisual>,
    grade: Grade,
    pagina: usize,
    x: f32,
}

impl Faixa {
    pub fn nova(gfx: &Rc<Gfx>, amb: Ambiente, grade: Grade) -> Result<Faixa> {
        let c = &gfx.compositor;
        let k = amb.escala;
        let (raiz, trilho) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let (realce, pontos, ponto) = (gfx.layer()?, gfx.layer()?, gfx.layer()?);
        realce.visual.SetOpacity(0.0)?;
        trilho.Children()?.InsertAtTop(&realce.visual)?;
        raiz.Children()?.InsertAtTop(&trilho)?;
        for v in [&pontos.visual, &ponto.visual] {
            raiz.Children()?.InsertAtTop(v)?;
        }
        let a = grade.caixa(0);
        realce.paint(a.w, a.h, k, |p| {
            let r = p.area();
            p.fill(r, 20.0, amb.destaque.mix(Color::WHITE, 0.7).alpha(0.17));
            p.stroke(r, 20.0, 1.0, Color::WHITE.alpha(0.20));
        })?;
        ponto.paint(8.0, 8.0, k, |p| p.circle(4.0, 4.0, 4.0, Color::WHITE.alpha(0.95)))?;
        let (celulas, saindo) = Default::default();
        Ok(Faixa { gfx: gfx.clone(), amb, raiz, trilho, realce, realcado: None, pontos, ponto, pontinhos: Default::default(), celulas, saindo, grade, pagina: 0, x: 0.0 })
    }

    fn px(&self, v: f32) -> f32 {
        (v * self.amb.escala).round()
    }
    fn largura(&self) -> f32 {
        self.px(self.grade.w)
    }
    pub fn icone(&self, id: &str) -> Option<&Layer> {
        self.celulas.get(id).map(|c| &c.icone)
    }
    pub fn icones(&self) -> impl Iterator<Item = &Layer> {
        self.celulas.values().map(|c| &c.icone)
    }
    /// O canto do ícone, em pixels da `raiz` com a página já parada; `None` se está em outra página.
    pub fn lugar_do_icone(&self, id: &str) -> Option<(f32, f32)> {
        let c = self.celulas.get(id).filter(|c| c.posicao / self.grade.por_pagina() == self.pagina)?;
        let (dx, dy) = self.icone_na_celula();
        Some((c.onde.0 + self.x + dx, c.onde.1 + dy))
    }
    fn icone_na_celula(&self) -> (f32, f32) {
        (((self.grade.caixa(0).w * self.amb.escala - self.px(ICONE)) / 2.0).round(), self.px(14.0))
    }
    /// Enquanto um app é arrastado, o ícone dele está sob o ponteiro e não aqui.
    pub fn esconder_icone(&self, id: &str, sim: bool) -> Result<()> {
        let Some(c) = self.celulas.get(id) else { return Ok(()) };
        fade(&c.icone.visual, None, if sim { 0.0 } else { 1.0 }, Duration::ZERO, Duration::ZERO)?;
        fade(&c.nome.visual, None, if sim { NOME_LONGE } else { 1.0 }, self.amb.movimento.content_in(), Duration::ZERO)
    }

    /// Onde fica uma posição da lista, em pixels do trilho.
    fn lugar(&self, posicao: usize) -> (f32, f32) {
        let n = self.grade.por_pagina();
        let a = self.grade.caixa(posicao % n);
        ((posicao / n) as f32 * self.largura() + self.px(a.x), self.px(a.y))
    }

    /// Deixa prontas a página atual e as vizinhas. `nova_lista` tira o que saiu da lista e leva o resto ao
    /// novo lugar; sem ela o que ficou longe continua até `varrer`, porque ainda pode estar passando.
    pub fn arrumar(&mut self, v: &Vista, arrastado: Option<&str>, nova_lista: bool, animar: bool) -> Result<()> {
        self.grade = v.grade;
        let n = self.grade.por_pagina();
        let mov = self.amb.movimento;
        let largura = self.largura();
        let mola = mov.follow().filter(|_| animar && self.pagina == v.pagina);
        if nova_lista {
            let ficam: HashMap<&str, usize> = v.coisas.iter().map(|(p, c)| (c.id, *p)).collect();
            // Quem sai desta página some onde está; no lugar novo, fora da vista, nasce outra.
            let some = |id: &str, c: &Celula| ficam.get(id).is_none_or(|p| animar && c.pagina(largura) == self.pagina && p / n != v.pagina);
            let fora: Vec<String> = self.celulas.iter().filter(|(id, c)| some(id, c)).map(|(id, _)| id.clone()).collect();
            for c in fora.iter().filter_map(|id| self.celulas.remove(id)) {
                if animar && c.pagina(largura) == self.pagina {
                    fade(&c.raiz, None, 0.0, mov.content_out(), Duration::ZERO)?;
                    self.saindo.push(c.raiz);
                } else {
                    self.trilho.Children()?.Remove(&c.raiz)?;
                }
            }
        }
        for (p, coisa) in &v.coisas {
            let p = *p;
            let (x, y) = self.lugar(p);
            if let Some(c) = self.celulas.get_mut(coisa.id) {
                c.pintar(self.amb.escala, coisa)?;
                c.posicao = p;
                if c.onde != (x, y) {
                    let perto = c.pagina(largura) == v.pagina && p / n == v.pagina;
                    c.onde = (x, y);
                    glide(&c.raiz, x, y, mola.filter(|_| perto))?;
                }
            } else {
                let c = self.celula(p, (x, y), coisa)?;
                c.raiz.SetOffset(v3(x, y))?;
                self.trilho.Children()?.InsertAtTop(&c.raiz)?;
                if animar && nova_lista && p / n == v.pagina {
                    fade(&c.raiz, Some(0.0), 1.0, mov.content_in(), Duration::ZERO)?;
                }
                self.celulas.insert(coisa.id.into(), c);
                if arrastado == Some(coisa.id) {
                    self.esconder_icone(coisa.id, true)?;
                }
            }
        }
        self.virar(v.pagina, animar && !nova_lista)?;
        self.realcar(v.escolhido, animar)?;
        self.arrumar_pontos(v, animar)
    }

    fn celula(&self, posicao: usize, onde: (f32, f32), coisa: &Coisa) -> Result<Celula> {
        let raiz = self.gfx.compositor.CreateContainerVisual()?;
        let (icone, nome) = (self.gfx.layer()?, self.gfx.layer()?);
        let a = self.grade.caixa(0);
        let lado = self.px(ICONE);
        let (dx, dy) = self.icone_na_celula();
        icone.visual.SetOffset(v3(dx, dy))?;
        icone.visual.SetCenterPoint(v3(lado / 2.0, lado / 2.0))?;
        nome.visual.SetOffset(v3(self.px((a.w - NOME.0) / 2.0), self.px(96.0)))?;
        raiz.Children()?.InsertAtTop(&icone.visual)?;
        raiz.Children()?.InsertAtTop(&nome.visual)?;
        let mut c = Celula { raiz, icone, nome, onde, posicao, pintado: String::new(), icones: vec![] };
        c.pintar(self.amb.escala, coisa)?;
        Ok(c)
    }

    fn virar(&mut self, pagina: usize, animar: bool) -> Result<()> {
        self.pagina = pagina;
        let x = -(pagina as f32) * self.largura();
        if std::mem::replace(&mut self.x, x) == x {
            return Ok(());
        }
        // Sem passar do ponto: numa tela inteira, o ricochete mostraria a página ao lado.
        glide(&self.trilho, x, 0.0, self.amb.movimento.retreat().filter(|_| animar))
    }
    fn realcar(&mut self, escolhido: Option<usize>, animar: bool) -> Result<()> {
        let mov = self.amb.movimento;
        let v = &self.realce.visual;
        match escolhido {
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
        self.realcado = escolhido;
        Ok(())
    }
    fn arrumar_pontos(&mut self, v: &Vista, animar: bool) -> Result<()> {
        let n = self.grade.paginas(v.total);
        let (a, b) = (self.grade.ponto(0, n), self.grade.ponto(v.pagina, n));
        let mudou = self.pontinhos != (n, a);
        if mudou {
            self.pontinhos = (n, a);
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

    /// Solta o que já não se vê nem está ao lado; com `tudo`, também o que se vê.
    pub fn varrer(&mut self, tudo: bool) -> Result<()> {
        let filhos = self.trilho.Children()?;
        for v in self.saindo.drain(..) {
            filhos.Remove(&v)?;
        }
        let n = self.grade.por_pagina();
        let pagina = self.pagina;
        let longe: Vec<String> = self.celulas.iter().filter(|(_, c)| tudo || (c.posicao / n).abs_diff(pagina) > 1).map(|(id, _)| id.clone()).collect();
        for c in longe.iter().filter_map(|id| self.celulas.remove(id)) {
            filhos.Remove(&c.raiz)?;
        }
        Ok(())
    }

    /// Na primeira ou na última página a faixa cede um pouco e volta.
    pub fn ceder(&self, para_frente: bool) -> Result<()> {
        if self.amb.movimento.reduced {
            return Ok(());
        }
        let c = &self.gfx.compositor;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(0.3, self.x + self.px(if para_frente { -36.0 } else { 36.0 }), &ease(c)?)?;
        a.InsertKeyFrameWithEasingFunction(1.0, self.x, &ease(c)?)?;
        a.SetDuration(span(Duration::from_millis(420)))?;
        self.trilho.StartAnimation(h!("Offset.X"), &a)
    }
}

impl Celula {
    fn pagina(&self, largura: f32) -> usize {
        (self.onde.0 / largura) as usize
    }
    fn pintar(&mut self, k: f32, c: &Coisa) -> Result<()> {
        // Sem imagem, o ícone é a inicial do nome.
        let igual = self.icones.len() == c.apps.len()
            && self.icones.iter().zip(&c.apps).all(|((nome, icone), b)| match (icone, &b.icone) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => *nome == b.app.nome,
                _ => false,
            });
        if !igual {
            self.icone.paint(ICONE, ICONE, k, |p| pintar_icone(p, c))?;
            self.icones = c.apps.iter().map(|i| (i.app.nome.clone(), i.icone.clone())).collect();
        }
        if self.pintado != c.nome {
            self.nome.paint(NOME.0, NOME.1, k, |p| {
                let t = |cor| texto(13.0, 500, Align::Center, cor);
                p.text(c.nome, p.area().offset(0.0, 1.0), t(Color::BLACK.alpha(0.45)));
                p.text(c.nome, p.area(), t(Color::WHITE));
            })?;
            self.pintado = c.nome.into();
        }
        Ok(())
    }
}

/// O ícone do app, ou o quadro de vidro com as miniaturas da pasta.
pub fn pintar_icone(p: &mut Painter, c: &Coisa) {
    if c.pasta {
        quadro(p);
    }
    for (i, item) in c.apps.iter().enumerate() {
        let r = if c.pasta { rect(10.0 + (i % 3) as f32 * 18.0, 10.0 + (i / 3) as f32 * 18.0, 16.0, 16.0) } else { p.area() };
        match item.icone.as_deref().and_then(bitmap) {
            Some(b) => p.image_fit(&b, r, 1.0),
            None => inicial(p, r, &item.app.nome),
        }
    }
}

/// Vidro do tamanho da área toda.
pub fn quadro(p: &mut Painter) {
    let r = p.area().inset(2.0, 2.0);
    let raio = r.w * 0.24;
    p.fill_gradient(r, raio, &[(0.0, Color::WHITE.alpha(0.30)), (1.0, Color::WHITE.alpha(0.18))], false);
    p.stroke(r, raio, 1.0, Color::WHITE.alpha(0.30));
}
