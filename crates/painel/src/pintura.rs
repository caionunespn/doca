//! O que é pintado em cada peça. Medidas em pixels lógicos.
use crate::calendario::DIAS;
use crate::plano::*;
use crate::Aba;
use doca_idioma::t;
use doca_tipos::Imagem;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::rc::Rc;

fn estilo(size: f32, weight: u16, color: Color) -> TextStyle {
    TextStyle { size, weight, align: Align::Left, color, wrap: false }
}
fn tom(t: Tom, p: &Palette) -> Color {
    match t {
        Tom::Texto => p.text,
        Tom::Suave => p.dim,
        Tom::Fraco => p.faint,
    }
}

/// `None` se o tamanho não bate com os pixels.
fn bitmap(i: &Imagem) -> Option<Rc<Bitmap>> {
    let certo = i.largura > 0 && i.altura > 0 && i.bgra.len() as u64 == i.largura as u64 * i.altura as u64 * 4;
    certo.then(|| Bitmap::new(i.largura, i.altura, i.bgra.clone()))
}

/// O ícone, ou uma placa com a inicial numa cor que o nome escolhe.
fn icone(q: &Painter, f: &Foto, nome: &str, a: Rect) {
    if let Some(b) = f.0.as_deref().and_then(bitmap) {
        return q.image_fit(&b, a, 1.0);
    }
    let h = nome.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let cor = Color::from_hsl(h as f32, 0.62, 0.52);
    q.fill_gradient(a, a.w * 0.26, &[(0.0, cor.mix(Color::WHITE, 0.22)), (1.0, cor.mix(Color::BLACK, 0.14))], false);
    let letra: String = nome.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().collect();
    q.text(&letra, a, TextStyle { align: Align::Center, ..estilo(a.w * 0.54, 600, Color::WHITE) });
}

pub fn peca(q: &mut Painter, d: &Desenho, p: &Palette) {
    let a = q.area();
    match d {
        Desenho::Nada => {}
        Desenho::Cartao => q.fill(a, 14.0, p.card),
        Desenho::CartaoCor(cor) => {
            q.fill(a, 14.0, p.card);
            let stops = if p.dark {
                [(0.0, cor.mix(Color::BLACK, 0.35).alpha(0.36)), (0.55, cor.mix(Color::BLACK, 0.55).alpha(0.16)), (1.0, cor.alpha(0.03))]
            } else {
                [(0.0, cor.mix(Color::WHITE, 0.25).alpha(0.30)), (0.55, cor.mix(Color::WHITE, 0.55).alpha(0.14)), (1.0, cor.alpha(0.02))]
            };
            q.fill_gradient(a, 14.0, &stops, true);
            q.stroke(a, 14.0, 1.0, cor.alpha(if p.dark { 0.24 } else { 0.26 }));
        }
        Desenho::Secao(t) => q.text(t, a, estilo(12.0, 600, p.dim)),
        Desenho::Titulo(t) => q.text(t, a.inset(9.0, 0.0), estilo(14.0, 600, p.text)),
        Desenho::Texto(t, align, c) => q.text(t, a, TextStyle { align: *align, ..estilo(12.0, if *align == Align::Center { 600 } else { 400 }, tom(*c, p)) }),
        Desenho::Glifo(g, t, c) => q.icon(*g, a, *t, tom(*c, p)),
        Desenho::Musica { titulo, artista, capa } => musica(q, titulo, artista, capa, p),
        Desenho::Deslizante { valor, apagado, fino, cor } => deslizante(q, *valor, *apagado, *fino, *cor, p),
        Desenho::Saida { nome, ativa, aberta, entrada } => {
            let (g, t) = match ativa {
                None => (if *entrada { '\u{E720}' } else { '\u{E7F5}' }, 15.0),
                Some(true) => ('\u{E73E}', 13.0),
                Some(false) => (' ', 13.0),
            };
            q.icon(g, rect(1.0, 0.0, 34.0, a.h), t, if ativa.is_some() { p.accent } else { p.text });
            q.text(nome, rect(42.0, 0.0, a.w - 42.0 - 36.0, a.h - 1.0), estilo(12.5, if *ativa == Some(true) { 600 } else { 400 }, if *ativa == Some(false) { p.dim } else { p.text }));
            if ativa.is_none() {
                q.icon(if *aberta { '\u{E70E}' } else { '\u{E70D}' }, rect(a.w - 34.0, 0.0, 34.0, a.h), 10.0, p.dim);
            }
        }
        Desenho::Programa { nome, icone: i } => {
            icone(q, i, nome, rect(0.0, 7.0, 26.0, 26.0));
            q.text(nome, rect(36.0, 1.0, a.w - 40.0, 18.0), estilo(12.5, 500, p.text));
        }
        Desenho::Icone { nome, icone: i } => icone(q, i, nome, a.center(16.0, 16.0)),
        Desenho::Atalho(i) => {
            let (g, nome, _) = ATALHOS[*i];
            q.fill(a, 12.0, p.card);
            q.icon(g, rect(0.0, 7.0, a.w, 22.0), 17.0, p.text);
            q.text(t(nome), rect(2.0, 31.0, a.w - 4.0, 16.0), TextStyle { align: Align::Center, ..estilo(11.0, 400, p.dim) });
        }
        Desenho::Chave { glifo, ligado } => {
            q.fill(a, a.h / 2.0, if *ligado { p.accent } else { p.track });
            q.icon(*glifo, a, 16.0, if *ligado { p.on_accent } else { p.text });
        }
        Desenho::Radio { nome, estado, aberta } => {
            let w = a.w - 30.0;
            q.text(nome, rect(6.0, 4.0, w, 18.0), estilo(12.5, 600, p.text));
            q.text(estado, rect(6.0, 21.0, w, 17.0), estilo(11.5, 400, p.dim));
            q.icon(if *aberta { '\u{E70E}' } else { '\u{E70D}' }, rect(a.w - 24.0, 0.0, 20.0, a.h), 10.0, p.dim);
        }
        Desenho::Linha { glifo, nome, detalhe, ativa } => {
            q.icon(*glifo, rect(1.0, 0.0, 34.0, a.h), 15.0, if *ativa { p.accent } else { p.text });
            let w = q.measure(detalhe, 11.5, 400);
            q.text(nome, rect(42.0, 0.0, a.w - 42.0 - w - 22.0, a.h - 1.0), estilo(12.5, if *ativa { 600 } else { 400 }, p.text));
            q.text(detalhe, rect(a.w - w - 12.0, 0.0, w + 2.0, a.h - 1.0), estilo(11.5, 400, p.dim));
        }
        Desenho::Semana(inicio) => {
            for (i, c) in a.columns(7, 0.0).into_iter().enumerate() {
                q.text(t(DIAS[(i + *inicio as usize) % 7]), c, TextStyle { align: Align::Center, ..estilo(11.0, 500, p.faint) });
            }
        }
        Desenho::Dias { mes, hoje, inicio } => {
            let h = a.h / 6.0;
            for (i, (dia, deste)) in mes.grade(*inicio).into_iter().enumerate() {
                let c = rect((i % 7) as f32 * a.w / 7.0, (i / 7) as f32 * h, a.w / 7.0, h);
                let e_hoje = deste && *hoje == (*mes, dia);
                if e_hoje {
                    q.circle(c.cx(), c.cy(), 13.0, p.accent);
                }
                let (peso, cor) = match (e_hoje, deste) {
                    (true, _) => (700, p.on_accent),
                    (_, true) => (400, p.text),
                    _ => (400, p.faint.alpha(p.faint.a * 0.7)),
                };
                q.text(&dia.to_string(), c.offset(0.0, -0.5), TextStyle { align: Align::Center, ..estilo(12.5, peso, cor) });
            }
        }
        Desenho::Grupo { nome, quantos } => {
            icone(q, &Foto(None), nome, rect(2.0, 5.0, 16.0, 16.0));
            let w = q.measure(nome, 12.0, 600).min(a.w - 70.0);
            q.text(nome, rect(25.0, 0.0, w + 1.0, a.h - 1.0), estilo(12.0, 600, p.dim));
            if *quantos > 1 {
                q.text(&quantos.to_string(), rect(25.0 + w + 8.0, 0.0, 30.0, a.h - 1.0), estilo(12.0, 400, p.faint));
            }
        }
        Desenho::Aviso { titulo, texto, hora } => {
            q.fill(a, 14.0, p.card);
            q.text(titulo, rect(14.0, 9.0, AVISO.1, 20.0), estilo(13.0, 600, p.text));
            q.text(hora, rect(a.w - 36.0 - 74.0, 9.0, 74.0, 20.0), TextStyle { align: Align::Right, ..estilo(11.5, 400, p.dim) });
            if !texto.is_empty() {
                q.text(texto, rect(14.0, 30.0, AVISO.0, a.h - 38.0), TextStyle { wrap: true, ..estilo(TEXTO_AVISO, 400, p.dim) });
            }
        }
        Desenho::Recado(g, t) => {
            q.icon(*g, rect(0.0, 4.0, a.w, 30.0), 24.0, p.faint);
            q.text(t, rect(0.0, 42.0, a.w, 20.0), TextStyle { align: Align::Center, ..estilo(13.0, 500, p.dim) });
        }
        Desenho::Botao(t) => {
            q.fill(a, 10.0, p.accent);
            q.text(t, a.offset(0.0, -0.5), TextStyle { align: Align::Center, ..estilo(12.5, 600, p.on_accent) });
        }
    }
}

fn musica(q: &Painter, titulo: &str, artista: &str, capa: &Foto, p: &Palette) {
    let c = rect(0.0, 0.0, 72.0, 72.0);
    match capa.0.as_deref().and_then(bitmap) {
        Some(b) => q.image(&b, c, 10.0, 1.0),
        None => {
            q.fill_gradient(c, 10.0, &[(0.0, p.accent.mix(Color::WHITE, 0.15)), (1.0, p.accent.mix(Color::BLACK, 0.25))], false);
            q.icon('\u{EC4F}', c, 28.0, p.on_accent.alpha(0.85));
        }
    }
    q.stroke(c, 10.0, 1.0, if p.dark { Color::WHITE.alpha(0.12) } else { Color::BLACK.alpha(0.10) });
    let w = q.size.0 - 84.0;
    let titulo = if titulo.trim().is_empty() { t("Sem título") } else { titulo };
    q.text(titulo, rect(84.0, 0.0, w, 20.0), estilo(14.0, 600, p.text));
    q.text(artista, rect(84.0, 19.0, w, 17.0), estilo(12.5, 400, p.dim));
}

fn deslizante(q: &Painter, valor: f32, apagado: bool, fino: bool, cor: Option<Color>, p: &Palette) {
    let a = q.area();
    let (r, h) = (botao(fino), if fino { 4.0 } else { 6.0 });
    let x = x_de(a, fino, valor);
    let trilho = rect(a.x + 1.0, a.cy() - h / 2.0, a.w - 2.0, h);
    let mut cheia = cor.unwrap_or(p.accent);
    if !p.dark && cor.is_some() {
        for _ in 0..10 {
            if cheia.contrast(Color::WHITE) >= 3.5 {
                break;
            }
            cheia = cheia.mix(Color::BLACK, 0.08);
        }
    }
    q.fill(trilho, h / 2.0, p.text.alpha(if p.dark { 0.17 } else { 0.13 }));
    q.fill(rect(trilho.x, trilho.y, x - trilho.x, h), h / 2.0, if apagado { p.faint } else { cheia });
    // Um halo escuro no lugar da sombra solta o botão do trilho.
    q.circle(x, a.cy(), r, Color::BLACK.alpha(if p.dark { 0.30 } else { 0.22 }));
    q.circle(x, a.cy(), r - 1.0, Color::WHITE.mix(Color::BLACK, if apagado && p.dark { 0.25 } else { 0.0 }));
}

pub fn abas(q: &Painter, aba: Aba, avisos: usize, p: &Palette) {
    let a = q.area();
    for (c, t, e) in [(rect(0.0, 0.0, a.w / 2.0, a.h), t("Controles"), Aba::Controles), (rect(a.w / 2.0, 0.0, a.w / 2.0, a.h), t("Avisos"), Aba::Avisos)] {
        let cor = if e == aba { p.text } else { p.dim };
        let w = q.measure(t, 13.0, 600);
        let n = if e == Aba::Avisos && avisos > 0 { avisos.min(99).to_string() } else { String::new() };
        let wn = if n.is_empty() { 0.0 } else { q.measure(&n, 11.0, 600).max(8.0) + 10.0 };
        let x = c.cx() - (w + if wn > 0.0 { wn + 6.0 } else { 0.0 }) / 2.0;
        q.text(t, rect(x, -0.5, w + 2.0, a.h), estilo(13.0, 600, cor));
        if wn > 0.0 {
            let b = rect(x + w + 6.0, a.cy() - 8.0, wn, 16.0);
            q.fill(b, 8.0, p.accent);
            q.text(&n, b, TextStyle { align: Align::Center, ..estilo(11.0, 600, p.on_accent) });
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn imagem_quebrada_vira_inicial() {
        assert!(bitmap(&Imagem { largura: 2, altura: 2, bgra: vec![0; 15] }).is_none());
        assert!(bitmap(&Imagem { largura: 0, altura: 0, bgra: vec![] }).is_none());
        assert!(bitmap(&Imagem { largura: 2, altura: 2, bgra: vec![0; 16] }).is_some());
    }
}
