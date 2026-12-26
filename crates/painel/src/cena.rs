//! O que está na tela. Recebe planos em pixels lógicos e só mexe no que mudou desde o último; quem anima
//! é o compositor. A origem é o canto da janela que mostra, que tem a altura do monitor.
use crate::ambiente::Ambiente;
use crate::papel;
use crate::pintura;
use crate::plano::*;
use crate::Aba;
use smooth_compose::glass::{fade, go, put, scale, single, span};
use smooth_compose::parts::{glide, soft_edges, Frame};
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Shape, TextStyle};
use smooth_motion::{Animated, Motion, Spring};
use smooth_shapes::color::Palette;
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// Espaço para a sombra em volta do painel.
const MARGEM: f32 = 44.0;
const JA: Duration = Duration::ZERO;

struct Zoninha {
    /// Corta o que rola para fora.
    base: ContainerVisual,
    corre: ContainerVisual,
    rol: Animated,
    realce: Frame,
    pecas: ContainerVisual,
    anel: Frame,
    barra: Frame,
    /// Vista, total e escala ligados à fórmula da barra.
    barra_medida: Option<(f32, f32, f32)>,
}

/// Sem passar do ponto: uma lista que quica no fim ou a cada dente parece solta.
pub fn mola_rolagem(m: &Motion) -> Option<Spring> {
    (!m.reduced).then_some(Spring::new(24.0, 1.0))
}

fn rolar_visual(v: &Visual, a: &mut Animated, alvo: f32, mola: Option<Spring>, agora: Instant) -> Result<()> {
    if a.target() == alvo && (mola.is_some() || a.settled(agora)) {
        return Ok(());
    }
    let de = a.value(agora);
    let vel = a.glide(agora, alvo, mola);
    match mola {
        Some(s) if !a.settled(agora) => {
            let x = v.Compositor()?.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(de)?)?;
            x.SetInitialVelocity(vel)?;
            x.SetFinalValue(&single(alvo)?)?;
            v.StartAnimation(h!("Offset.Y"), &x)
        }
        _ => {
            v.SetOffset(Vector3 { X: 0.0, Y: alvo, Z: 0.0 })?;
            put(v, h!("Offset.Y"), alvo)
        }
    }
}

struct Viva {
    peca: Peca,
    camada: Layer,
    /// Lugar na lista, vista e total de quando as bordas foram suavizadas.
    macia: Option<(f32, f32, f32)>,
}

struct Folha {
    aba: Aba,
    raiz: ContainerVisual,
    /// Na ordem de `Zona`.
    zonas: [Zoninha; 3],
    vivas: Vec<Viva>,
}

pub struct Cena {
    pub gfx: Rc<Gfx>,
    pub amb: Ambiente,
    pub mov: Motion,
    p: Palette,
    pub palco: ContainerVisual,
    vidro: Glass,
    pilula: Frame,
    folhas: ContainerVisual,
    nomes: Layer,
    pintadas: Option<(Aba, usize)>,
    etiqueta: Glass,
    camada_etiqueta: Layer,
    dica: Option<(String, Rect)>,
    papel: Option<Layer>,
    _estilos: [GlassStyle; 2],
    folha: Option<Folha>,
    /// O que está sumindo e de onde tirar depois.
    restos: Vec<(ContainerVisual, Visual)>,
    /// A borda parada do painel, a partir do topo do monitor: o fundo dele, ou o topo se ele `desce` de uma barra no alto.
    borda: f32,
    desce: bool,
    pub pinturas: u32,
}

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl Cena {
    pub fn nova(gfx: &Rc<Gfx>, amb: Ambiente) -> Result<Cena> {
        let (c, k) = (&gfx.compositor, amb.escala);
        let mov = Motion { reduced: amb.calmo, ..Default::default() };
        // Mais encorpado que a dock: aqui há texto pequeno.
        let mut p = Palette::new(amb.escuro, amb.destaque, if amb.escuro { 0.60 } else { 0.52 });
        p.rim = p.rim.alpha(if amb.escuro { 0.30 } else { 0.95 });
        let papel = if amb.transparente { None } else { papel::borrado(gfx, amb.largura as f32, amb.altura as f32).ok() };
        let fundo = || -> Result<Backdrop> {
            Ok(match &papel {
                _ if amb.transparente => Backdrop::Live,
                Some(l) => Backdrop::Wallpaper(l.brush().cast()?),
                None => Backdrop::Solid,
            })
        };
        let forca = if amb.escuro { 0.85 } else { 0.5 };
        let estilos = [GlassStyle::new(gfx, fundo()?, k, forca)?, GlassStyle::new(gfx, fundo()?, k * 0.4, forca)?];
        let area = ((LARGURA * k).round() + 2.0 * (MARGEM * k).round(), amb.altura as f32);

        let palco = c.CreateContainerVisual()?;
        palco.SetSize(v2(area.0, area.1))?;
        palco.SetOpacity(0.0)?;
        let vidro = Glass::new(gfx, area)?;
        vidro.style(&estilos[0], &p)?;
        // Presa pelo topo e pela direita: a mesma mola move o topo e a altura, então o fundo não sai do lugar.
        vidro.set_anchor(1.0, 0.0)?;
        vidro.show()?;
        let dentro = c.CreateContainerVisual()?;
        vidro.content.Children()?.InsertAtTop(&dentro)?;
        vidro.pin(&dentro, (LARGURA * k).round(), area.1)?;

        let (poco, nomes, folhas) = (gfx.layer()?, gfx.layer()?, c.CreateContainerVisual()?);
        let a = crate::plano::poco();
        let pilula = Frame::new(gfx, ((LARGURA * k).round(), 80.0 * k), 0.0, p.raised)?;
        poco.paint(a.w, a.h, k, |q| q.fill(q.area(), 12.0, p.well))?;
        for l in [&poco, &nomes] {
            l.visual.SetOffset(Vector3 { X: (a.x * k).round(), Y: (a.y * k).round(), Z: 0.0 })?;
        }
        for v in [&poco.visual.cast::<Visual>()?, &pilula.visual.cast()?, &folhas.cast()?, &nomes.visual.cast()?] {
            dentro.Children()?.InsertAtTop(v)?;
        }

        let etiqueta = Glass::new(gfx, area)?;
        etiqueta.over()?;
        etiqueta.style(&estilos[1], &Palette::new(amb.escuro, amb.destaque, 0.80))?;
        etiqueta.show()?;
        etiqueta.root.SetOpacity(0.0)?;
        let camada_etiqueta = gfx.layer()?;
        let presa = c.CreateContainerVisual()?;
        etiqueta.pin(&presa, 0.0, 0.0)?;
        presa.Children()?.InsertAtTop(&camada_etiqueta.visual)?;
        etiqueta.content.Children()?.InsertAtTop(&presa)?;
        for g in [&vidro, &etiqueta] {
            palco.Children()?.InsertAtTop(&g.root)?;
        }
        Ok(Cena {
            gfx: gfx.clone(),
            amb,
            mov,
            p,
            palco,
            vidro,
            pilula,
            folhas,
            nomes,
            pintadas: None,
            etiqueta,
            camada_etiqueta,
            dica: None,
            papel,
            _estilos: estilos,
            folha: None,
            restos: vec![],
            borda: 0.0,
            desce: false,
            pinturas: 0,
        })
    }

    /// Encosta o painel no canto pedido, sem sair do monitor. Devolve o retângulo da janela que mostra.
    pub fn encosta(&mut self, (direita, borda, desce): (i32, i32, bool)) -> Result<(i32, i32, i32, i32)> {
        let (a, k) = (self.amb, self.amb.escala);
        let (l, m) = ((LARGURA * k).round() as i32, (MARGEM * k).round() as i32);
        let direita = direita.min(a.x + a.largura).max(a.x + l);
        (self.borda, self.desce) = ((borda - a.y).clamp(1, a.altura) as f32, desce);
        let x = direita - l - m;
        if let Some(b) = &self.papel {
            b.brush().SetOffset(v2((a.x - x) as f32, 0.0))?;
        }
        Ok((x, a.y, l + 2 * m, a.altura))
    }
    /// A altura que o painel pode ter.
    pub fn maximo(&self) -> f32 {
        self.espaco() / self.amb.escala - 10.0
    }
    fn espaco(&self) -> f32 {
        if self.desce {
            self.amb.altura as f32 - self.borda
        } else {
            self.borda
        }
    }
    /// O painel dentro da janela que mostra, parado, para uma altura lógica.
    pub fn ret(&self, altura: f32) -> Rect {
        let k = self.amb.escala;
        let h = (altura * k).round().min(self.espaco());
        rect((MARGEM * k).round(), if self.desce { self.borda } else { self.borda - h }, (LARGURA * k).round(), h)
    }

    fn zoninha(&self) -> Result<Zoninha> {
        let (c, k) = (&self.gfx.compositor, self.amb.escala);
        let quadro = |linha, cor| Frame::new(&self.gfx, (0.0, 0.0), linha, cor);
        let z = Zoninha {
            base: c.CreateContainerVisual()?,
            corre: c.CreateContainerVisual()?,
            rol: Animated::new(0.0),
            realce: quadro(0.0, self.p.text.alpha(if self.p.dark { 0.10 } else { 0.07 }))?,
            pecas: c.CreateContainerVisual()?,
            anel: quadro((2.0 * k).round(), self.p.accent)?,
            barra: quadro(0.0, self.p.text.alpha(0.28))?,
            barra_medida: None,
        };
        z.base.SetClip(&c.CreateInsetClip()?)?;
        for v in [&z.realce.visual.cast::<Visual>()?, &z.pecas.cast()?, &z.anel.visual.cast()?] {
            z.corre.Children()?.InsertAtTop(v)?;
        }
        z.base.Children()?.InsertAtTop(&z.corre)?;
        z.base.Children()?.InsertAtTop(&z.barra.visual)?;
        Ok(z)
    }

    /// Põe a folha da aba pedida no lugar da que está. Devolve se trocou.
    fn folhear(&mut self, aba: Aba, anima: bool) -> Result<bool> {
        if self.folha.as_ref().is_some_and(|f| f.aba == aba) {
            return Ok(false);
        }
        let raiz = self.gfx.compositor.CreateContainerVisual()?;
        let zonas = [self.zoninha()?, self.zoninha()?, self.zoninha()?];
        zonas[1].corre.Children()?.InsertAbove(&zonas[2].base, &zonas[1].pecas)?;
        raiz.Children()?.InsertAtTop(&zonas[1].base)?;
        raiz.Children()?.InsertAtTop(&zonas[0].base)?;
        self.folhas.Children()?.InsertAtTop(&raiz)?;
        let lado = if aba == Aba::Avisos { 1.0 } else { -1.0 } * 26.0 * self.amb.escala;
        if let Some(f) = self.folha.take() {
            fade(&f.raiz, None, 0.0, self.mov.content_out(), JA)?;
            go(&f.raiz, h!("Offset.X"), None, -lado, self.mov.panel(), JA)?;
            self.restos.push((self.folhas.clone(), f.raiz.cast()?));
        }
        if anima {
            fade(&raiz, Some(0.0), 1.0, self.mov.content_in(), self.mov.content_out() / 2)?;
            go(&raiz, h!("Offset.X"), Some(lado), 0.0, self.mov.panel(), JA)?;
        }
        self.folha = Some(Folha { aba, raiz, zonas, vivas: vec![] });
        Ok(true)
    }

    /// Leva a tela ao plano.
    pub fn aplicar(&mut self, aba: Aba, avisos: usize, plano: &Plano, rol: Rolagem, anima: bool) -> Result<()> {
        let k = self.amb.escala;
        let mola = if anima { self.mov.panel() } else { None };
        let folheou = self.folhear(aba, anima)?;
        self.vidro.move_to(Shape { rect: self.ret(plano.altura), radius: (RAIO * k).round() }, mola)?;
        if self.pintadas != Some((aba, avisos)) {
            let a = poco();
            self.nomes.paint(a.w, a.h, k, |q| pintura::abas(q, aba, avisos, &self.p))?;
            self.pinturas += 1;
            self.pintadas = Some((aba, avisos));
            if let Some(p) = plano.peca(&Id::Aba(aba)) {
                self.pilula.go(p.area.scale(k), 9.0 * k, if anima { self.mov.follow() } else { None }, JA)?;
            }
        }
        // Numa folha nova tudo já nasce no lugar; quem entra é ela inteira.
        let (mola, anima) = if folheou { (None, false) } else { (mola, anima) };
        let largura = (LARGURA * k).round();
        let Some(f) = &self.folha else { return Ok(()) };
        for (z, j) in f.zonas.iter().zip([Vista { y: 0.0, h: plano.altura, total: plano.altura }, plano.corpo, plano.lista]) {
            z.base.SetSize(v2(largura, (j.h * k).round()))?;
            glide(&z.base, 0.0, (j.y * k).round(), mola)?;
            for q in [&z.realce, &z.anel] {
                q.visual.SetSize(v2(largura, (j.total * k).ceil()))?;
            }
            z.barra.visual.SetSize(v2(largura, (j.h * k).round()))?;
        }
        self.rolar(plano, rol, if anima { mola_rolagem(&self.mov) } else { None })?;
        self.pecas(plano, rol, mola, anima)
    }

    /// Só a rolagem mudou.
    pub fn rolar(&mut self, plano: &Plano, rol: Rolagem, mola: Option<Spring>) -> Result<()> {
        let k = self.amb.escala;
        let agora = Instant::now();
        let Some(f) = &mut self.folha else { return Ok(()) };
        let [_, corpo, lista] = &mut f.zonas;
        for (z, j, r) in [(corpo, plano.corpo, rol.0), (lista, plano.lista, rol.1)] {
            rolar_visual(&z.corre.cast()?, &mut z.rol, -(r * k).round(), mola, agora)?;
            match j.barra(r) {
                Some((_, t)) => {
                    z.barra.go(rect(LARGURA - 8.5, 4.0, 3.0, t).scale(k), 1.5 * k, None, self.mov.content_in())?;
                    let medida = Some((j.h, j.total, k));
                    if z.barra_medida != medida {
                        // A barra segue o mesmo movimento da lista, quadro a quadro, sem mola própria.
                        let sobra = (j.sobra() * k).max(1.0);
                        let curso = (j.h - 8.0 - t).max(0.0) * k;
                        let e = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Clamp(-s.Offset.Y / {sobra}, 0, 1) * {curso}")))?;
                        e.SetReferenceParameter(h!("s"), &z.corre)?;
                        z.barra.visual.StartAnimation(h!("Offset.Y"), &e)?;
                        z.barra_medida = medida;
                    }
                }
                None => {
                    z.barra.hide(JA)?;
                    z.barra_medida = None;
                }
            }
        }
        Ok(())
    }

    /// Cria, move, repinta ou tira peças. Da lista, só existem as que estão perto da vista.
    pub fn pecas(&mut self, plano: &Plano, rol: Rolagem, mola: Option<Spring>, anima: bool) -> Result<()> {
        let k = self.amb.escala;
        let Some(f) = &mut self.folha else { return Ok(()) };
        let mut velhas = std::mem::take(&mut f.vivas);
        let vista = plano.lista.h;
        let perto = |p: &Peca, n: f32| p.zona != Zona::Lista || (p.area.bottom() > rol.1 - n * vista && p.area.y < rol.1 + (1.0 + n) * vista);
        for p in plano.pecas.iter().filter(|p| p.desenho != Desenho::Nada) {
            let i = velhas.iter().position(|v| v.peca.id == p.id && v.peca.zona == p.zona);
            if !perto(p, if i.is_some() { 3.0 } else { 1.0 }) {
                continue;
            }
            let (x, y) = ((p.area.x * k).round(), (p.area.y * k).round());
            let pinta = |l: &Layer| l.paint(p.area.w, p.area.h, k, |q| pintura::peca(q, &p.desenho, &self.p));
            let mut v = match i {
                Some(i) => {
                    let v = velhas.swap_remove(i);
                    if v.peca.desenho != p.desenho || (v.peca.area.w, v.peca.area.h) != (p.area.w, p.area.h) {
                        pinta(&v.camada)?;
                        self.pinturas += 1;
                    }
                    if (v.peca.area.x, v.peca.area.y) != (p.area.x, p.area.y) {
                        glide(&v.camada.visual, x, y, mola)?;
                    }
                    Viva { peca: p.clone(), ..v }
                }
                None => {
                    let camada = self.gfx.layer()?;
                    pinta(&camada)?;
                    self.pinturas += 1;
                    glide(&camada.visual, x, y, None)?;
                    let filhos = f.zonas[p.zona as usize].pecas.Children()?;
                    // Um cartão que chega depois não cobre o que já está lá.
                    if matches!(p.desenho, Desenho::Cartao | Desenho::CartaoCor(_)) {
                        filhos.InsertAtBottom(&camada.visual)?;
                    } else {
                        filhos.InsertAtTop(&camada.visual)?;
                    }
                    if anima {
                        fade(&camada.visual, Some(0.0), 1.0, self.mov.content_in(), JA)?;
                    }
                    Viva { peca: p.clone(), camada, macia: None }
                }
            };
            let rola = p.zona == Zona::Lista && plano.lista.sobra() > 0.5;
            let macia = rola.then_some((y, (plano.lista.h * k).round(), (plano.lista.total * k).round()));
            if v.macia != macia {
                match macia {
                    Some((y, vista, total)) => soft_edges(&self.gfx, &v.camada, &f.zonas[2].corre.cast()?, y, vista, total, (16.0 * k).round())?,
                    None => v.camada.visual.SetBrush(v.camada.brush())?,
                }
                v.macia = macia;
            }
            f.vivas.push(v);
        }
        for v in velhas {
            let pai = &f.zonas[v.peca.zona as usize].pecas;
            fade(&v.camada.visual, None, 0.0, if anima { self.mov.content_out() } else { JA }, JA)?;
            self.restos.push((pai.clone(), v.camada.visual.cast()?));
        }
        Ok(())
    }

    /// Tira da árvore o que já sumiu.
    pub fn faxina(&mut self) {
        for (pai, v) in self.restos.drain(..) {
            let _ = pai.Children().and_then(|c| c.Remove(&v));
        }
    }
    pub fn tem_restos(&self) -> bool {
        !self.restos.is_empty()
    }
    /// Solta tudo o que foi pintado: fechado, o painel guarda só o vidro.
    pub fn esvaziar(&mut self) {
        self.faxina();
        if let Some(f) = self.folha.take() {
            let _ = self.folhas.Children().and_then(|c| c.Remove(&f.raiz));
        }
    }

    fn quadro(&self, p: Option<&Peca>, qual: fn(&Zoninha) -> &Frame) -> Result<()> {
        let Some(f) = &self.folha else { return Ok(()) };
        for (i, z) in f.zonas.iter().enumerate() {
            match p.filter(|p| p.zona as usize == i) {
                Some(p) => qual(z).go(p.area.scale(self.amb.escala), p.alvo.unwrap_or(0.0) * self.amb.escala, self.mov.follow(), self.mov.content_in())?,
                None => qual(z).hide(self.mov.content_in())?,
            }
        }
        Ok(())
    }
    /// O que está sob o ponteiro. Um controle deslizante já responde com o botão.
    pub fn realca(&self, p: Option<&Peca>) -> Result<()> {
        self.quadro(p.filter(|p| !matches!(p.id, Id::Ctl(_))), |z| &z.realce)
    }
    /// O que tem o teclado.
    pub fn anela(&self, p: Option<&Peca>) -> Result<()> {
        self.quadro(p, |z| &z.anel)
    }
    pub fn aperta(&self, sim: bool) -> Result<()> {
        let Some(f) = &self.folha else { return Ok(()) };
        f.zonas.iter().try_for_each(|z| z.realce.squeeze(if sim { 2.0 * self.amb.escala } else { 0.0 }, self.mov.feedback()))
    }

    /// Mostra um nome acima de `a`, na janela que mostra, ou esconde a etiqueta.
    pub fn dica(&mut self, nova: Option<(String, Rect)>) -> Result<()> {
        let k = self.amb.escala;
        if self.dica == nova {
            return Ok(());
        }
        let Some((texto, a)) = &nova else {
            self.dica = None;
            return fade(&self.etiqueta.root, None, 0.0, self.mov.content_out(), JA);
        };
        let estilo = TextStyle { size: 12.5, weight: 500, align: Align::Center, color: self.p.text, wrap: false };
        let w = ((self.gfx.shared.measure(texto, estilo.size, estilo.weight, None).0 + 22.0).min(LARGURA) * k).ceil();
        let h = (27.0 * k).round();
        if self.dica.as_ref().is_none_or(|d| d.0 != *texto) {
            self.camada_etiqueta.paint(w / k, h / k, k, |q| q.text(texto, rect(8.0, -0.5, q.size.0 - 16.0, q.size.1), estilo))?;
        }
        let largura = (LARGURA + 2.0 * MARGEM) * k;
        let x = (a.cx() - w / 2.0).clamp(8.0 * k, (largura - 8.0 * k - w).max(8.0 * k)).round();
        // Sem mola: deslizar com a largura mudando deixaria o texto fora do lugar.
        self.etiqueta.move_to(Shape { rect: rect(x, (a.y - h - 5.0 * k).round(), w, h), radius: (8.0 * k).round() }, None)?;
        if self.dica.is_none() {
            fade(&self.etiqueta.root, None, 1.0, self.mov.content_in(), JA)?;
        }
        self.dica = nova;
        Ok(())
    }

    /// Sobe da ilha. Se ainda estava saindo, só dá meia-volta.
    /// Para que lado fica a barra de onde ele sai: 1 embaixo, -1 no alto.
    fn para_fora(&self) -> f32 {
        if self.desce {
            -1.0
        } else {
            1.0
        }
    }
    pub fn entrar(&self, do_zero: bool) -> Result<()> {
        let (k, mola) = (self.amb.escala, self.mov.panel());
        self.palco.SetCenterPoint(Vector3 { X: ((MARGEM + LARGURA) * k).round(), Y: self.borda, Z: 0.0 })?;
        let de = |v: f32| do_zero.then_some(v);
        go(&self.palco, h!("Offset.Y"), de(self.para_fora() * 34.0 * k), 0.0, mola, JA)?;
        scale(&self.palco, de(0.92), 1.0, mola, JA)?;
        fade(&self.palco, de(0.0), 1.0, self.mov.popover(), JA)
    }
    /// Devolve quanto leva.
    pub fn sair(&self) -> Result<Duration> {
        let (k, t) = (self.amb.escala, self.mov.popover());
        go(&self.palco, h!("Offset.Y"), None, self.para_fora() * 22.0 * k, self.mov.retreat(), JA)?;
        scale(&self.palco, None, 0.95, self.mov.retreat(), JA)?;
        fade(&self.palco, None, 0.0, t, JA)?;
        Ok(t)
    }
}
