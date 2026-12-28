//! O que se vê: o vidro, a busca, a lista e os dois botões. Existe só enquanto a janela está aberta, para o que
//! foi pintado ir embora junto. Medidas em pixels lógicos, a partir do canto do vidro.
use crate::ambiente::Ambiente;
use crate::fundo::Foto;
use crate::historico::{ha, Item, Miniatura, Modelo, Tipo};
use crate::segredo::{zerar, zerar_texto};
use doca_idioma::t;
use smooth_compose::glass::{go, put};
use smooth_compose::parts::Caret;
use smooth_compose::{Align, Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Painter, Shape, TextStyle};
use smooth_motion::Animated;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

const LARGURA: f32 = 420.0;
const ALTURA: f32 = 480.0;
/// Onde cabe a sombra.
const MARGEM: f32 = 42.0;
const CANTO: f32 = 22.0;
const TOPO: f32 = 62.0;
const PE: f32 = 50.0;
/// Quanto da lista fica pintado além do que se vê, para ela poder deslizar.
const SOBRA: f32 = 160.0;
const FOLGA: f32 = 4.0;
const BUSCA: Rect = rect(14.0, 14.0, LARGURA - 28.0, 38.0);
/// Onde o texto fica dentro dela.
const CAMPO: Rect = rect(BUSCA.x + 38.0, BUSCA.y, BUSCA.w - 54.0, BUSCA.h);

/// O que há sob o ponteiro.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Alvo {
    Item(u64),
    Limpar,
    Apagar,
    Busca,
    Vidro,
    Fora,
}

pub struct Cena {
    gfx: Rc<Gfx>,
    pub amb: Ambiente,
    alto: f32,
    /// Da janela, com a margem: x, y, largura e altura em pixels da tela.
    pub lugar: (i32, i32, i32, i32),
    p: Palette,
    vidro: Glass,
    papel: Layer,
    fixo: Layer,
    lista: Layer,
    cursor: Caret,
    /// Quanto do começo de uma busca comprida ficou para fora do campo.
    sobra: Cell<f32>,
    rolagem: Animated,
}

fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}
fn letra(size: f32, weight: u16, align: Align, color: Color) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}
fn altura(i: &Item) -> f32 {
    if i.novo.miniatura.is_some() {
        88.0
    } else {
        62.0
    }
}

impl Cena {
    pub fn nova(gfx: &Rc<Gfx>, alvo: &DesktopWindowTarget, amb: Ambiente, fundo: i32) -> Result<Cena> {
        let c = &gfx.compositor;
        let k = amb.escala;
        let q = |v: f32| (v * k).round();
        // Numa tela baixa a lista encolhe.
        let alto = ALTURA.min((fundo - amb.y) as f32 / k - 12.0).max(TOPO + PE + 62.0).floor();
        let (m, w, h) = (q(MARGEM), q(LARGURA), q(alto));
        let lugar = (amb.x + (amb.w - w as i32) / 2 - m as i32, fundo - h as i32 - m as i32, (w + 2.0 * m) as i32, (h + 2.0 * m) as i32);
        let area = (w + 2.0 * m, h + 2.0 * m);
        let p = Palette::new(amb.escuro, amb.destaque, if amb.escuro { 0.70 } else { 0.62 });

        let vidro = Glass::new(gfx, area)?;
        vidro.move_to(Shape { rect: rect(m, m, w, h), radius: q(CANTO) }, None)?;
        let dentro = c.CreateContainerVisual()?;
        dentro.SetOffset(v3(m, m))?;
        dentro.SetSize(Vector2 { X: w, Y: h })?;
        let (papel, fixo, lista) = (gfx.layer()?, gfx.layer()?, gfx.layer()?);
        let janela = c.CreateContainerVisual()?;
        janela.SetOffset(v3(0.0, q(TOPO)))?;
        janela.SetSize(Vector2 { X: w, Y: h - q(TOPO) - q(PE) })?;
        janela.SetClip(&c.CreateInsetClip()?)?;
        janela.Children()?.InsertAtTop(&lista.visual)?;
        lista.visual.SetOffset(v3(0.0, -q(SOBRA)))?;
        let cursor = Caret::new(gfx, p.accent)?;
        for v in [&fixo.visual.cast::<Visual>()?, &janela.cast()?, &cursor.visual.cast()?] {
            dentro.Children()?.InsertAtTop(v)?;
        }
        vidro.content.Children()?.InsertAtTop(&dentro)?;
        alvo.SetRoot(&vidro.root)?;
        Ok(Cena { gfx: gfx.clone(), amb, alto, lugar, p, vidro, papel, fixo, lista, cursor, sobra: Cell::new(0.0), rolagem: Animated::new(0.0) })
    }

    /// Sem foto o vidro fica fosco.
    pub fn vestir(&self, foto: Option<Foto>) -> Result<()> {
        let fundo = match foto {
            Some(f) => {
                let b = Bitmap::new(f.w, f.h, f.bgra);
                self.papel.paint(f.w as f32, f.h as f32, 1.0, |p| p.image(&b, p.area(), 0.0, 1.0))?;
                self.papel.stretch()?;
                Backdrop::Wallpaper(self.papel.brush().cast()?)
            }
            None => Backdrop::Solid,
        };
        self.vidro.style(&GlassStyle::new(&self.gfx, fundo, self.amb.escala, if self.amb.escuro { 0.85 } else { 0.5 })?, &self.p)
    }
    /// Cresce de baixo, de onde se clicou.
    pub fn entrar(&self) -> Result<()> {
        let k = self.amb.escala;
        self.vidro.pop_in(((MARGEM + LARGURA / 2.0) * k, (MARGEM + self.alto) * k), self.amb.movimento.popover())
    }
    pub fn sair(&self) -> Result<Duration> {
        let t = self.amb.movimento.popover() * 3 / 4;
        self.vidro.pop_out(t).map(|_| t)
    }

    fn vista(&self) -> f32 {
        self.alto - TOPO - PE
    }
    fn limite(&self, m: &Modelo) -> f32 {
        (m.visiveis().map(altura).sum::<f32>() + 2.0 * FOLGA - self.vista()).max(0.0)
    }
    /// Cada item da lista com seu lugar no vidro, já rolado.
    fn linhas<'a>(&self, m: &'a Modelo) -> impl Iterator<Item = (&'a Item, Rect)> {
        let mut y = TOPO + FOLGA - self.rolagem.target();
        m.visiveis().map(move |i| {
            let r = rect(8.0, y, LARGURA - 16.0, altura(i));
            y += r.h;
            (i, r)
        })
    }
    fn botoes(&self) -> [(Alvo, &'static str, Rect); 2] {
        let y = self.alto - PE + 8.0;
        [(Alvo::Limpar, t("Limpar tudo"), rect(10.0, y, 104.0, 34.0)), (Alvo::Apagar, t("Apagar tudo, até os fixados"), rect(LARGURA - 10.0 - 206.0, y, 206.0, 34.0))]
    }
    /// `x` e `y` em pixels da janela.
    pub fn em(&self, m: &Modelo, x: i32, y: i32) -> Alvo {
        let k = self.amb.escala;
        let (x, y) = (x as f32 / k - MARGEM, y as f32 / k - MARGEM);
        if !rect(0.0, 0.0, LARGURA, self.alto).contains(x, y) {
            return Alvo::Fora;
        }
        if (TOPO..self.alto - PE).contains(&y) {
            return self.linhas(m).find(|(_, r)| r.contains(x, y)).map_or(Alvo::Vidro, |(i, _)| Alvo::Item(i.id));
        }
        if BUSCA.contains(x, y) {
            return Alvo::Busca;
        }
        self.botoes().into_iter().find(|b| !m.itens.is_empty() && b.2.contains(x, y)).map_or(Alvo::Vidro, |b| b.0)
    }

    /// O lugar no texto da busca mais perto de `x`, em pixels da janela.
    pub fn letra_em(&self, m: &Modelo, x: i32) -> usize {
        let x = x as f32 / self.amb.escala - MARGEM - CAMPO.x + self.sobra.get();
        let n = self.gfx.shared.char_at(&m.busca.texto, 14.0, 400, x);
        m.busca.texto.char_indices().nth(n).map_or(m.busca.texto.len(), |(i, _)| i)
    }

    /// Rola `d` pixels lógicos. Não pinta.
    pub fn rolar(&mut self, m: &Modelo, d: f32) -> Result<()> {
        let agora = Instant::now();
        let para = (self.rolagem.target() + d).clamp(0.0, self.limite(m));
        if para == self.rolagem.target() {
            return Ok(());
        }
        let andou = (para - self.rolagem.value(agora)).clamp(-SOBRA, SOBRA);
        self.rolagem.set(para - andou);
        let mola = self.amb.movimento.retreat().filter(|_| andou.abs() > 0.5);
        self.rolagem.go(agora, para, mola);
        // A lista já é pintada no destino; o que desliza é o que falta.
        let k = self.amb.escala;
        let base = -(SOBRA * k).round();
        go(&self.lista.visual, h!("Offset.Y"), mola.map(|_| base + andou * k), base, mola, Duration::ZERO)
    }
    /// De uma vez: a busca trocou a lista.
    pub fn ao_topo(&mut self) -> Result<()> {
        self.rolagem.set(0.0);
        put(&self.lista.visual, h!("Offset.Y"), -(SOBRA * self.amb.escala).round())
    }
    /// O bastante para o escolhido aparecer inteiro.
    pub fn mostrar_escolhido(&mut self, m: &Modelo) -> Result<()> {
        let Some(r) = self.linhas(m).find(|(i, _)| Some(i.id) == m.escolhido).map(|(_, r)| r) else { return self.rolar(m, 0.0) };
        let acima = r.y - FOLGA - TOPO;
        let abaixo = r.bottom() + FOLGA - (self.alto - PE);
        self.rolar(m, if acima < 0.0 { acima } else { abaixo.max(0.0) })
    }

    pub fn pintar(&self, m: &Modelo, ligado: bool, sob: Option<Alvo>) -> Result<()> {
        self.pintar_fixo(m, ligado, sob)?;
        self.pintar_lista(m)
    }
    fn pintar_fixo(&self, m: &Modelo, ligado: bool, sob: Option<Alvo>) -> Result<()> {
        let (k, p) = (self.amb.escala, &self.p);
        let campo = CAMPO;
        // Com largura para quebrar, a medida não fica guardada: a busca pode repetir algo copiado.
        let ate = |i: usize| self.gfx.shared.measure(&m.busca.texto[..i], 14.0, 400, Some(1e5)).0;
        let (largura, cursor, marcado) = (ate(m.busca.texto.len()), ate(m.busca.cursor), m.busca.selecao());
        // Texto comprido só anda quando o cursor sairia do campo.
        let sobra = self.sobra.get().min(cursor).max(cursor - campo.w).clamp(0.0, (largura - campo.w).max(0.0));
        self.sobra.set(sobra);
        self.fixo.paint(LARGURA, self.alto, k, |q| {
            q.fill(BUSCA, BUSCA.h / 2.0, p.well);
            q.stroke(BUSCA, BUSCA.h / 2.0, 1.0, p.line);
            q.icon('\u{e721}', rect(BUSCA.x + 12.0, BUSCA.y, 18.0, BUSCA.h), 14.0, p.dim);
            if m.busca.texto.is_empty() {
                q.text(t("Buscar no que copiei"), campo.offset(5.0, 0.0), letra(14.0, 400, Align::Left, p.dim));
            } else {
                q.clip(campo);
                if !marcado.is_empty() {
                    let x = ate(marcado.start);
                    q.fill(rect(campo.x - sobra + x, campo.y + 8.0, ate(marcado.end) - x, campo.h - 16.0), 4.0, p.accent.alpha(0.35));
                }
                q.text(&m.busca.texto, rect(campo.x - sobra, campo.y, largura + 8.0, campo.h), letra(14.0, 400, Align::Left, p.text));
                q.unclip();
            }
            if m.lista.is_empty() {
                let (icone, frase) = match (ligado, m.itens.is_empty()) {
                    (false, _) => ('\u{e77f}', t("Guardar o que copio está desligado")),
                    (_, true) => ('\u{e77f}', t("O que você copiar aparece aqui")),
                    _ => ('\u{e721}', t("Nada encontrado")),
                };
                let y = TOPO + self.vista() / 2.0;
                q.icon(icone, rect(0.0, y - 52.0, LARGURA, 40.0), 32.0, p.faint);
                q.text(frase, rect(16.0, y - 2.0, LARGURA - 32.0, 24.0), letra(15.0, 400, Align::Center, p.dim));
            }
            q.fill(rect(0.0, self.alto - PE, LARGURA, 1.0), 0.0, p.line);
            for (alvo, nome, r) in self.botoes() {
                if sob == Some(alvo) {
                    q.fill(r, 10.0, p.track);
                }
                let cor = if alvo == Alvo::Apagar { p.bad } else { p.text };
                q.text(nome, r, letra(13.0, 500, Align::Center, if m.itens.is_empty() { p.faint } else { cor }));
            }
            let limite = self.limite(m);
            if limite > 0.0 {
                let v = self.vista();
                let h = (v * v / (v + limite)).max(28.0);
                q.fill(rect(LARGURA - 5.5, TOPO + (v - h) * self.rolagem.target() / limite, 3.0, h), 1.5, p.faint);
            }
        })?;
        let c = rect((campo.x + cursor - sobra + 1.0) * k, (BUSCA.cy() - 9.0) * k, 1.5 * k, 18.0 * k);
        self.cursor.place(c)
    }
    fn pintar_lista(&self, m: &Modelo) -> Result<()> {
        let agora = Instant::now();
        let sobe = SOBRA - TOPO;
        self.lista.paint(LARGURA, self.vista() + 2.0 * SOBRA, self.amb.escala, |q| {
            for (i, r) in self.linhas(m) {
                let r = r.offset(0.0, sobe);
                if q.sees(r) {
                    self.linha(q, i, r, Some(i.id) == m.escolhido, agora);
                }
            }
        })
    }
    fn linha(&self, q: &Painter, i: &Item, r: Rect, escolhido: bool, agora: Instant) {
        let p = &self.p;
        if escolhido {
            q.fill(r.inset(0.0, 1.0), 13.0, if p.dark { p.track } else { p.raised.alpha(0.72) });
        }
        let x = match &i.novo.miniatura {
            Some(mini) => {
                let a = rect(r.x + 10.0, r.cy() - 34.0, 112.0, 68.0);
                q.fill(a, 9.0, p.track);
                miniatura(q, mini, a, i.novo.medida);
                q.stroke(a, 9.0, 1.0, p.line);
                a.right()
            }
            None => {
                let a = rect(r.x + 10.0, r.cy() - 18.0, 36.0, 36.0);
                q.fill(a, 10.0, p.track);
                q.icon(if i.novo.tipo == Tipo::Texto { '\u{e8d2}' } else { '\u{e8b7}' }, a, 16.0, p.dim);
                a.right()
            }
        };
        let a = rect(x + 12.0, r.y, r.right() - 78.0 - x - 12.0, r.h);
        let s = i.resumo();
        if i.novo.tipo == Tipo::Texto {
            const DUAS: f32 = 37.0;
            let h = q.height(&s, 13.5, 400, a.w).min(DUAS);
            q.text(&s, a.center(a.w, h + 0.5), TextStyle { wrap: true, ..letra(13.5, 400, Align::Left, p.text) });
        } else if let Some((nome, resto)) = s.split_once('\n') {
            q.text(nome, rect(a.x, r.cy() - 19.0, a.w, 20.0), letra(13.5, 500, Align::Left, p.text));
            q.text(resto, rect(a.x, r.cy() + 1.0, a.w, 18.0), letra(12.0, 400, Align::Left, p.dim));
        }
        zerar_texto(s);
        let hora = rect(r.right() - 78.0, if i.fixado { r.cy() - 19.0 } else { r.cy() - 9.0 }, 66.0, 18.0);
        q.text(&ha(agora.saturating_duration_since(i.quando)), hora, letra(11.5, 400, Align::Right, p.dim));
        if i.fixado {
            q.icon('\u{e840}', rect(hora.right() - 15.0, r.cy() + 2.0, 15.0, 15.0), 13.0, p.accent);
        }
    }
}

fn miniatura(q: &Painter, m: &Miniatura, a: Rect, medida: (u32, u32)) {
    let b = Bitmap::new(m.largura, m.altura, m.bgra.to_vec());
    if medida.0 as f32 >= a.w && medida.1 as f32 >= a.h {
        q.image(&b, a, 9.0, 1.0);
    } else {
        // Uma imagem pequena não é ampliada.
        q.image_fit(&b, a.center((medida.0 as f32).min(a.w), (medida.1 as f32).min(a.h)), 1.0);
    }
    if let Ok(mut b) = Rc::try_unwrap(b) {
        zerar(&mut b.bgra);
    }
}
