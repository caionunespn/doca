//! O que é desenhado dentro das ilhas. Medidas em pixels lógicos.
use doca_idioma::{t, tf};
use doca_tipos::{App, Bateria, Escrita, Imagem, Marca, Musica, Progresso, Quem, Rede, Status, Timer, Uso, Volume};
use smooth_compose::painter::Shared;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_shapes::color::{rgb, Color, Palette};
use smooth_shapes::{rect, Rect};

pub const ALTURA_STATUS: f32 = 48.0;
const FOLGA: f32 = 6.0;
const PEGA: f32 = 14.0;
/// Até onde vão os pontinhos de pegar, que não correm com o resto.
pub const ATE_A_PEGA: f32 = FOLGA + PEGA;
const BOTAO: f32 = 36.0;
/// Do trilho do volume até as pontas do lugar dele.
const PONTA: f32 = 12.0;
const HORA: (f32, u16) = (14.0, 600);
const DATA: (f32, u16) = (11.5, 400);
const RESTA: (f32, u16) = (13.0, 600);

/// O que a ilha da direita mostra.
#[derive(Clone, Copy)]
pub struct Canto<'a> {
    pub s: &'a Status,
    pub musica: Option<&'a Musica>,
    pub timer: Option<&'a Timer>,
    /// O volume está aberto para ser arrastado.
    pub nivel: bool,
    /// Há uma versão nova da Doca.
    pub nova: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parte {
    /// Os pontinhos por onde se leva a barra.
    Pega,
    Capa,
    Tocar,
    Proxima,
    Timer,
    /// Só aparece quando há uma versão nova.
    Nova,
    /// Só com algum programa usando um.
    Microfone,
    Camera,
    Uso,
    /// Só com mais de um instalado.
    Teclado,
    Rede,
    Som,
    /// Onde se arrasta o volume; enquanto aberto, fica no lugar do que vem depois do som.
    Nivel,
    Bateria,
    Relogio,
    /// O botão que mostra a área de trabalho.
    Mesa,
}

/// Cada parte da ilha direita com seu lugar, e a largura da ilha.
/// `em_pe`: as partes vão uma embaixo da outra, e a hora é a única letra que cabe.
pub fn partes(Canto { s, musica, timer, nivel, nova }: Canto, letras: &Shared, em_pe: bool) -> (Vec<(Parte, Rect)>, f32) {
    let musica = musica.is_some();
    // Largura fixa: com a de cada segundo, a ilha tremeria.
    let resta = timer.map_or(0.0, |t| {
        let modelo = match t.total {
            36000.. => "00:00:00",
            3600.. => "0:00:00",
            _ => "00:00",
        };
        letras.measure(modelo, RESTA.0, RESTA.1, None).0.ceil() + 38.0
    });
    let relogio = letras.measure(&s.hora, HORA.0, HORA.1, None).0.max(letras.measure(&s.data, DATA.0, DATA.1, None).0).ceil() + 20.0;
    let (resta, relogio) = if em_pe { (44.0, 42.0) } else { (resta, relogio) };
    let mut x = FOLGA;
    let mut v = vec![];
    let todas = [
        (Parte::Pega, true, PEGA),
        (Parte::Capa, musica, BOTAO),
        (Parte::Tocar, musica, BOTAO - 4.0),
        (Parte::Proxima, musica, BOTAO - 4.0),
        (Parte::Timer, timer.is_some(), resta),
        (Parte::Nova, nova, BOTAO),
        (Parte::Microfone, s.microfone.is_some(), BOTAO - 4.0),
        (Parte::Camera, !s.camera.is_empty(), BOTAO - 4.0),
        (Parte::Uso, true, BOTAO),
        (Parte::Teclado, s.teclado.is_some(), BOTAO - 2.0),
        (Parte::Rede, true, BOTAO),
        (Parte::Som, s.volume.is_some(), BOTAO),
        (Parte::Bateria, s.bateria.is_some(), if em_pe { 30.0 } else { BOTAO + 6.0 }),
        (Parte::Relogio, true, relogio),
        (Parte::Mesa, true, BOTAO),
    ];
    for (p, tem, w) in todas {
        if tem {
            v.push((p, rect(x, FOLGA, w, ALTURA_STATUS - 2.0 * FOLGA)));
            x += w;
        }
    }
    if let Some(i) = v.iter().position(|p| nivel && p.0 == Parte::Som) {
        v.truncate(i + 1);
        let r = v[i].1;
        v.push((Parte::Nivel, rect(r.right(), r.y, x - r.right(), r.h)));
    }
    (v, x + FOLGA)
}

/// O volume, de 0 a 1, com a mão em `x` dentro da parte `a`. Em pé, o mais alto é em cima.
pub fn nivel_em(x: f32, a: Rect, em_pe: bool) -> f32 {
    let t = ((x - a.x - PONTA) / (a.w - 2.0 * PONTA)).clamp(0.0, 1.0);
    if em_pe {
        1.0 - t
    } else {
        t
    }
}

/// O que sobra de cada ponta com só a hora à vista: `presa` nos ícones, ela não tem pontinhos.
pub fn margem_da_hora(presa: bool) -> f32 {
    if presa {
        FOLGA
    } else {
        ATE_A_PEGA
    }
}
/// Das `partes`, só os pontinhos e a hora, com ela no meio da largura que a ilha passa a ter.
pub fn so_a_hora(partes: Vec<(Parte, Rect)>, presa: bool) -> (Vec<(Parte, Rect)>, f32) {
    let na_ponta = |p| if p == Parte::Relogio { margem_da_hora(presa) } else { FOLGA };
    let v: Vec<_> = partes.into_iter().filter(|p| p.0 == Parte::Relogio || p.0 == Parte::Pega && !presa).map(|(p, r)| (p, rect(na_ponta(p), r.y, r.w, r.h))).collect();
    let w = v.last().map_or(0.0, |p| p.1.right()) + margem_da_hora(presa);
    (v, w)
}

pub fn dica(p: Parte, Canto { s, musica, timer, .. }: Canto) -> Option<String> {
    let cento = |v: f32| (v * 100.0).round() as i32;
    let nomes = |v: &[Quem]| v.iter().map(|q| q.nome.as_str()).collect::<Vec<_>>().join(", ");
    match p {
        Parte::Pega => None,
        Parte::Capa => musica.map(|m| if m.artista.is_empty() { m.titulo.clone() } else { tf("{}, de {}", &[&m.titulo, &m.artista]) }),
        Parte::Tocar => musica.map(|m| if m.tocando { t("Pausar") } else { t("Tocar") }.into()),
        Parte::Proxima => Some(t("Próxima").into()),
        Parte::Timer => timer.map(|c| {
            match c {
                Timer { acabou: true, .. } => t("Acabou. Clique para tirar"),
                Timer { pausado: true, .. } => t("Continuar o timer"),
                Timer { descanso: true, .. } => t("Descanso. Clique para pausar"),
                _ => t("Pausar o timer"),
            }
            .into()
        }),
        Parte::Nova => Some(t("Há uma versão nova da Doca").into()),
        Parte::Microfone => s.microfone.as_ref().map(|m| tf(if m.mudo { "Microfone calado: {}. Clique para devolver" } else { "Microfone em uso: {}. Clique para calar" }, &[&nomes(&m.quem)])),
        Parte::Camera => Some(tf("Câmera em uso: {}", &[&nomes(&s.camera)])),
        Parte::Teclado => escrita(s).map(|e| e.nome.clone()),
        Parte::Mesa => Some(t("Área de trabalho").into()),
        Parte::Uso => Some(tf("Processador {}%, memória {}%", &[&cento(s.uso.processador), &cento(s.uso.memoria)])),
        Parte::Rede => Some(match s.rede {
            Rede::Nenhuma => t("Sem conexão").into(),
            Rede::Cabo => t("Rede cabeada").into(),
            Rede::Wifi(n) => tf("Wi-Fi, sinal {} de 4", &[&n.min(4)]),
        }),
        Parte::Som | Parte::Nivel => s.volume.map(|v| if v.mudo { t("Sem som").into() } else { tf("Volume {}%", &[&cento(v.nivel)]) }),
        Parte::Bateria => s.bateria.map(|b| tf(if b.carregando { "Bateria {}%, carregando" } else { "Bateria {}%" }, &[&cento(b.carga)])),
        Parte::Relogio => Some(format!("{}, {}", s.hora, s.data)),
    }
}

pub fn status(q: &mut Painter, Canto { s, musica, timer, .. }: Canto, partes: &[(Parte, Rect)], em_pe: bool, p: &Palette, cor_capa: Option<Color>) {
    if let (Some(cor), Some((_, a)), Some((_, b))) = (cor_capa, partes.iter().find(|p| p.0 == Parte::Capa), partes.iter().find(|p| p.0 == Parte::Proxima)) {
        let faixa = rect(a.x, a.y, b.right() - a.x, b.bottom() - a.y);
        let (esq, dir, borda) = if p.dark { (0.30, 0.08, 0.22) } else { (0.24, 0.06, 0.20) };
        q.fill_gradient(faixa, 11.0, &[(0.0, cor.alpha(esq)), (1.0, cor.alpha(dir))], true);
        q.stroke(faixa, 11.0, 1.0, cor.alpha(borda));
    }
    for (parte, a) in partes {
        match parte {
            Parte::Pega => pega(q, *a, em_pe, p),
            Parte::Capa => {
                let c = rect(a.cx() - 14.0, a.cy() - 14.0, 28.0, 28.0);
                match musica.and_then(|m| bitmap(m.capa.as_deref()?)) {
                    Some(b) => {
                        q.image(&b, c, 7.0, 1.0);
                        q.stroke(c, 7.0, 1.0, if p.dark { Color::WHITE.alpha(0.16) } else { Color::BLACK.alpha(0.10) });
                    }
                    None => {
                        q.fill(c, 7.0, p.text.alpha(0.14));
                        q.icon('\u{E8D6}', c, 14.0, p.text);
                    }
                }
            }
            Parte::Tocar => q.icon(if musica.is_some_and(|m| m.tocando) { '\u{E769}' } else { '\u{E768}' }, *a, 14.0, p.text),
            Parte::Proxima => q.icon('\u{E893}', *a, 14.0, p.text.alpha(if musica.is_some_and(|m| m.pode_avancar) { 1.0 } else { 0.35 })),
            Parte::Timer => {
                let Some(t) = timer else { continue };
                let cor = match t {
                    Timer { acabou: true, .. } => p.bad,
                    Timer { descanso: true, .. } => p.good,
                    _ => p.text,
                };
                let cor = if t.pausado { cor.alpha(0.5) } else { cor };
                let falta = if t.acabou { 1.0 } else { t.resta as f32 / t.total.max(1) as f32 };
                if em_pe {
                    q.ring(a.cx(), a.y + 14.0, 7.4, 2.2, falta, cor, p.text.alpha(0.18));
                    q.text(
                        &doca_tipos::formatar_tempo(t.resta),
                        rect(a.x - 4.0, a.y + 25.0, a.w + 8.0, 16.0),
                        TextStyle { size: 10.0, weight: RESTA.1, align: Align::Center, color: cor, wrap: false },
                    );
                    continue;
                }
                q.ring(a.x + 16.0, a.cy(), 7.4, 2.2, falta, cor, p.text.alpha(0.18));
                q.text(&doca_tipos::formatar_tempo(t.resta), rect(a.x + 29.0, a.y, a.w - 31.0, a.h), TextStyle { size: RESTA.0, weight: RESTA.1, align: Align::Left, color: cor, wrap: false });
            }
            Parte::Nova => q.icon('\u{E896}', *a, 15.0, p.accent),
            Parte::Mesa => mesa(q, *a, p),
            Parte::Microfone => {
                let mudo = s.microfone.as_ref().is_some_and(|m| m.mudo);
                em_uso(q, if mudo { '\u{EC54}' } else { '\u{E720}' }, *a, if mudo { p.text.alpha(0.6) } else { p.text }, (!mudo).then_some(rgb(0xff9f0a)));
            }
            Parte::Camera => em_uso(q, '\u{E722}', *a, p.text, Some(rgb(0x34c759))),
            Parte::Teclado => {
                let Some(e) = escrita(s) else { continue };
                let c = a.center(25.0, 19.0);
                q.stroke(c, 5.0, 1.3, p.text.alpha(0.5));
                q.text(&e.sigla, c, TextStyle { size: 11.0, weight: 600, align: Align::Center, color: p.text, wrap: false });
            }
            Parte::Uso => uso(q, s.uso, *a, p),
            Parte::Rede => rede(q, s.rede, *a, p),
            Parte::Som => som(q, s.volume.unwrap_or(Volume { nivel: 0.0, mudo: true }), *a, p),
            Parte::Nivel => {
                let v = s.volume.unwrap_or(Volume { nivel: 0.0, mudo: true });
                let t = if em_pe { a.center(5.0, a.h - 2.0 * PONTA) } else { a.center(a.w - 2.0 * PONTA, 5.0) };
                let n = v.nivel.clamp(0.0, 1.0);
                let (cheio, x, y) = if em_pe { (rect(t.x, t.bottom() - t.h * n, t.w, t.h * n), t.cx(), t.bottom() - t.h * n) } else { (rect(t.x, t.y, t.w * n, t.h), t.x + t.w * n, t.cy()) };
                q.fill(t, 2.5, p.text.alpha(0.18));
                q.fill(cheio, 2.5, if v.mudo { p.text.alpha(0.4) } else { p.accent });
                q.circle(x, y, 7.5, Color::BLACK.alpha(0.18));
                q.circle(x, y, 6.5, Color::WHITE);
            }
            Parte::Bateria => {
                if let Some(b) = s.bateria {
                    bateria(q, b, *a, p)
                }
            }
            Parte::Relogio => {
                let (hora, data, y) = if em_pe { (12.5, 9.5, 4.0) } else { (HORA.0, DATA.0, 1.0) };
                let linha = |y, h| rect(a.x - 4.0, a.y + y, a.w + 8.0, h);
                // "10:32 PM" não cabe em pé no tamanho normal.
                let hora = hora * (40.0 / q.measure(&s.hora, hora, HORA.1)).min(1.0).max(if em_pe { 0.0 } else { 1.0 });
                q.text(&s.hora, linha(y, 18.0), TextStyle { size: hora, weight: HORA.1, align: Align::Center, color: p.text, wrap: false });
                q.text(&if em_pe { dia_e_mes(&s.data) } else { s.data.clone() }, linha(y + 17.0, 16.0), TextStyle { size: data, weight: DATA.1, align: Align::Center, color: p.dim, wrap: false });
            }
        }
    }
}

/// O teclado em uso.
fn escrita(s: &Status) -> Option<&Escrita> {
    s.teclado.as_ref().and_then(|t| t.todos.get(t.atual))
}

/// Um ícone com a luzinha de que há alguém usando.
fn em_uso(q: &Painter, glifo: char, a: Rect, cor: Color, luz: Option<Color>) {
    q.icon(glifo, a, 15.5, cor);
    if let Some(l) = luz {
        q.circle(a.cx() + 8.0, a.cy() - 7.5, 2.9, l);
    }
}

/// Os seis pontinhos no meio de `a`; em pé, deitados.
pub fn pega(q: &Painter, a: Rect, em_pe: bool, p: &Palette) {
    for i in 0..6 {
        let (x, y) = ((i % 2) as f32 * 5.0 - 2.5, (i / 2) as f32 * 6.0 - 6.0);
        let (x, y) = if em_pe { (y, x) } else { (x, y) };
        q.circle(a.cx() + x, a.cy() + y, 1.25, p.text.alpha(0.45));
    }
}

/// De "sex., 25 de dez." fica "25 dez": o que cabe na barra em pé.
fn dia_e_mes(data: &str) -> String {
    let palavras: Vec<&str> = data.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty() && *p != "de").collect();
    let Some(dia) = palavras.iter().position(|p| p.starts_with(|c: char| c.is_ascii_digit())) else { return data.into() };
    // Em inglês o mês vem antes; em japonês e chinês, grudado no dia.
    let de = if dia + 1 == palavras.len() && palavras[dia].chars().all(|c| c.is_ascii_digit()) { dia.saturating_sub(1) } else { dia };
    palavras[de..].iter().take(if palavras[dia].ends_with('日') { 1 } else { 2 }).copied().collect::<Vec<_>>().join(" ")
}

/// Uma tela vazia com a barra dela.
fn mesa(q: &Painter, a: Rect, p: &Palette) {
    let c = rect(a.cx() - 9.0, a.cy() - 7.0, 18.0, 14.0);
    q.stroke(c, 3.6, 1.5, p.text);
    q.fill(rect(c.x + 4.5, c.bottom() - 4.4, 9.0, 1.7), 0.85, p.text);
}

/// O anel de fora é o processador, o de dentro a memória.
fn uso(q: &Painter, u: Uso, a: Rect, p: &Palette) {
    for (raio, v, cor) in [(9.3, u.processador, p.text), (5.4, u.memoria, p.text.alpha(0.62))] {
        q.ring(a.cx(), a.cy(), raio, 2.2, v, cor, p.text.alpha(0.18));
    }
}

fn rede(q: &Painter, r: Rede, a: Rect, p: &Palette) {
    match r {
        Rede::Cabo => q.icon('\u{E839}', a, 17.0, p.text),
        _ => {
            let barras = if let Rede::Wifi(n) = r { n.min(4) } else { 0 };
            let (x, y) = (a.cx(), a.cy() + 5.8);
            let cor = |n: u8| if barras >= n { p.text } else { p.text.alpha(0.28) };
            q.circle(x, y - 0.6, 1.7, cor(1));
            for (n, raio) in [(2, 5.0), (3, 9.0), (4, 13.0)] {
                q.arc(x, y, raio, 1.7, -0.115, 0.115, cor(n));
            }
            if r == Rede::Nenhuma {
                q.circle(x + 6.5, y - 1.5, 4.6, p.bad);
                q.fill(rect(x + 4.2, y - 2.2, 4.6, 1.4), 0.7, Color::WHITE);
            }
        }
    }
}

/// O cone é feito de colunas de um pixel: a borda de cima e a de baixo saem suavizadas.
fn som(q: &Painter, v: Volume, a: Rect, p: &Palette) {
    let px = 1.0 / q.scale;
    let grade = |v: f32| (v * q.scale).round() * px;
    let (x, y) = (grade(a.cx() - 9.0), a.cy());
    let (caixa, cone) = (4.0, 5.5);
    q.fill(rect(x, y - 2.7, caixa + 1.0, 5.4), 1.2, p.text);
    let n = (cone * q.scale) as i32;
    for i in 0..n {
        let h = 2.7 + 3.8 * (i as f32 + 0.5) / n as f32;
        // As duas últimas colunas arredondam a boca.
        let h = h - (i + 2 - n).max(0) as f32 * 0.5;
        q.fill(rect(grade(x + caixa) + i as f32 * px, y - h, px, 2.0 * h), 0.0, p.text);
    }
    let fonte = x + caixa + 2.5;
    if v.mudo {
        q.icon('\u{E711}', rect(x + 11.5, y - 5.0, 10.0, 10.0), 9.5, p.text);
        return;
    }
    for (raio, de) in [(6.0, 0.005), (9.3, 0.34), (12.6, 0.67)] {
        let cor = if v.nivel >= de { p.text } else { p.text.alpha(0.28) };
        q.arc(fonte, y, raio, 1.6, 0.25 - 0.12, 0.25 + 0.12, cor);
    }
}

fn bateria(q: &Painter, b: Bateria, a: Rect, p: &Palette) {
    let c = rect(a.cx() - 14.0, a.cy() - 6.5, 25.0, 13.0);
    q.stroke(c, 4.2, 1.3, p.text.alpha(0.5));
    q.fill(rect(c.right() + 1.2, c.cy() - 2.2, 1.9, 4.4), 0.95, p.text.alpha(0.5));
    let cor = match b {
        Bateria { carregando: true, .. } => p.good,
        Bateria { carga, .. } if carga <= 0.2 => p.bad,
        _ => p.text,
    };
    let d = c.inset(2.4, 2.4);
    q.fill(rect(d.x, d.y, (d.w * b.carga.clamp(0.0, 1.0)).max(2.0), d.h), 2.0, cor);
    if b.carregando {
        // Um contorno da cor do vidro separa o raio do preenchimento.
        raio(q, c.cx(), c.cy(), 1.3, p.solid);
        raio(q, c.cx(), c.cy(), 0.0, p.text);
    }
}

/// O raio da bateria, em linhas de um pixel como o cone do som. `mais` engorda dos dois lados.
fn raio(q: &Painter, x: f32, y: f32, mais: f32, cor: Color) {
    let px = 1.0 / q.scale;
    let y = (y * q.scale).round() * px;
    let reta = |de: (f32, f32), ate: (f32, f32), t: f32| de.0 + (ate.0 - de.0) * (t - de.1) / (ate.1 - de.1);
    let n = (6.5 * q.scale) as i32;
    for i in -n..n {
        let t = (i as f32 + 0.5) * px;
        let esq = if t < 1.0 { reta((1.2, -6.5), (-3.6, 1.0), t) } else { reta((-0.5, 1.0), (-1.2, 6.5), t) };
        let dir = if t < -1.0 { reta((1.2, -6.5), (0.5, -1.0), t) } else { reta((3.6, -1.0), (-1.2, 6.5), t) };
        q.fill(rect(x + esq - mais, y + i as f32 * px, dir - esq + 2.0 * mais, px), 0.0, cor);
    }
}

/// Por cima do ícone, no canto de cima, a contagem ou o selo; embaixo, o progresso.
pub fn marca(q: &mut Painter, m: &Marca, p: &Palette) {
    let l = q.size.0;
    let lado = l * 0.36;
    if let Some(n) = m.contagem {
        let texto = if n > 99 { "99+".into() } else { n.to_string() };
        let tamanho = lado * 0.66;
        let w = (q.measure(&texto, tamanho, 700) + lado * 0.5).max(lado);
        let a = rect(l - w, 0.0, w, lado);
        q.fill(a, lado / 2.0, rgb(0xf0383f));
        q.text(&texto, a, TextStyle { size: tamanho, weight: 700, align: Align::Center, color: Color::WHITE, wrap: false });
    } else if let Some(b) = m.selo.as_deref().and_then(bitmap) {
        q.image_fit(&b, rect(l - lado, 0.0, lado, lado), 1.0);
    }
    let Some(progresso) = m.progresso else { return };
    let (v, cor) = match progresso {
        // Sem quanto falta, a barra inteira só diz que há algo andando.
        Progresso::Sem => (1.0, Color::WHITE.alpha(0.7)),
        Progresso::Normal(v) => (v, p.good),
        Progresso::Pausado(v) => (v, rgb(0xffc531)),
        Progresso::Erro(v) => (v, p.bad),
    };
    let a = rect(l * 0.12, l * 0.80, l * 0.76, l * 0.10);
    q.fill(a.inset(-l * 0.02, -l * 0.02), a.h, Color::BLACK.alpha(0.62));
    q.fill(rect(a.x, a.y, (a.w * v.clamp(0.0, 1.0)).max(a.h), a.h), a.h / 2.0, cor);
}

pub fn lancador(q: &mut Painter, escuro: bool) {
    let l = q.size.0;
    let a = placa(l);
    let fundo = if escuro { [rgb(0x747a8a), rgb(0x3c404c)] } else { [rgb(0xffffff), rgb(0xd9dde6)] };
    q.fill_gradient(a, canto(a), &[(0.0, fundo[0]), (1.0, fundo[1])], false);
    q.stroke(a, canto(a), l / 48.0 * 0.8, if escuro { Color::WHITE.alpha(0.20) } else { Color::BLACK.alpha(0.10) });
    let cores = [0xff5f57, 0xffa02e, 0xffd23f, 0x35c759, 0x2fc4b8, 0x32a5ff, 0x5b6cff, 0xb45cf0, 0xff5c9e];
    let (lado, vao) = (a.w * 0.19, a.w * 0.085);
    let i0 = (a.w - 3.0 * lado - 2.0 * vao) / 2.0;
    for (i, c) in cores.into_iter().enumerate() {
        let r = rect(a.x + i0 + (i % 3) as f32 * (lado + vao), a.y + i0 + (i / 3) as f32 * (lado + vao), lado, lado);
        q.fill_gradient(r, lado * 0.3, &[(0.0, rgb(c).mix(Color::WHITE, 0.18)), (1.0, rgb(c))], false);
    }
}

/// Um ícone desenhado ocupa um pouco menos que o quadro, como os do Windows.
fn placa(l: f32) -> Rect {
    rect(0.0, 0.0, l, l).inset(l * 0.045, l * 0.045)
}
fn canto(a: Rect) -> f32 {
    a.w * 0.235
}

pub fn bitmap(i: &Imagem) -> Option<std::rc::Rc<Bitmap>> {
    let certo = i.largura > 0 && i.altura > 0 && i.bgra.len() as u64 == i.largura as u64 * i.altura as u64 * 4;
    certo.then(|| Bitmap::new(i.largura, i.altura, i.bgra.clone()))
}

/// Se quase tudo que se vê na figura é branco, ela some no vidro claro.
fn quase_branca(i: &Imagem) -> bool {
    let (mut vistos, mut brancos) = (0u32, 0u32);
    for p in i.bgra.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        vistos += 1;
        // Pré-multiplicado: o branco de uma borda suave vale o alfa dela.
        brancos += (p[..3].iter().all(|c| *c as u32 * 100 >= p[3] as u32 * 88)) as u32;
    }
    vistos > 0 && brancos * 100 >= vistos * 88
}

pub fn icone(q: &mut Painter, app: &App, imagem: Option<&Imagem>, escuro: bool) {
    if let Some(b) = imagem.and_then(bitmap) {
        if !escuro && imagem.is_some_and(quase_branca) {
            let a = placa(q.size.0);
            q.fill_gradient(a, canto(a), &[(0.0, rgb(0xa3abba)), (1.0, rgb(0x7d8696))], false);
            return q.image_fit(&b, a.inset(a.w * 0.13, a.w * 0.13), 1.0);
        }
        return q.image_fit(&b, q.area(), 1.0);
    }
    let a = placa(q.size.0);
    // O nome escolhe a cor, então ela é a mesma todo dia.
    let h = app.nome.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let cor = Color::from_hsl(h as f32, 0.62, 0.52);
    q.fill_gradient(a, canto(a), &[(0.0, cor.mix(Color::WHITE, 0.22)), (1.0, cor.mix(Color::BLACK, 0.14))], false);
    let letra: String = app.nome.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().collect();
    q.text(&letra, a, TextStyle { size: a.w * 0.52, weight: 600, align: Align::Center, color: Color::WHITE, wrap: false });
}

#[cfg(test)]
mod testes {
    use super::*;
    use doca_tipos::{Microfone, Teclado};
    #[test]
    fn imagem_quebrada_vira_inicial() {
        assert!(bitmap(&Imagem { largura: 2, altura: 2, bgra: vec![0; 15] }).is_none());
        assert!(bitmap(&Imagem { largura: 0, altura: 0, bgra: vec![] }).is_none());
        assert!(bitmap(&Imagem { largura: 2, altura: 2, bgra: vec![0; 16] }).is_some());
    }
    #[test]
    fn data_curta() {
        assert_eq!(["sex., 25 de dez.", "Fri, Dec 25", "12月25日 金", "12월 25일 금", "hoje"].map(dia_e_mes), ["25 dez", "Dec 25", "12月25日", "12월 25일", "hoje"]);
    }
    #[test]
    fn partes_somem_sem_aparelho() {
        let letras = smooth_compose::Gfx::fonts().unwrap();
        let mut s = Status { hora: "14:32".into(), ..Default::default() };
        fn so(s: &Status) -> Canto<'_> {
            Canto { s, musica: None, timer: None, nivel: false, nova: false }
        }
        assert_eq!(partes(so(&s), &letras, false).0.iter().map(|p| p.0).collect::<Vec<_>>(), [Parte::Pega, Parte::Uso, Parte::Rede, Parte::Relogio, Parte::Mesa]);
        s.volume = Some(Volume { nivel: 0.5, mudo: false });
        s.bateria = Some(Bateria { carga: 0.5, carregando: false });
        let musica = Musica { titulo: "a".into(), artista: String::new(), capa: None, tocando: true, posicao: 0.0, duracao: 0.0, pode_voltar: false, pode_avancar: false };
        let timer = Timer { resta: 9, total: 60, pausado: false, acabou: false, descanso: false };
        let (v, w) = partes(Canto { musica: Some(&musica), timer: Some(&timer), ..so(&s) }, &letras, false);
        assert_eq!(v.len(), 11);
        assert_eq!(partes(Canto { nova: true, ..so(&s) }, &letras, false).0[1].0, Parte::Nova);
        assert!(v.windows(2).all(|p| p[0].1.right() == p[1].1.x) && v[10].1.right() < w);
        assert_eq!(dica(Parte::Som, so(&s)).as_deref(), Some("Volume 50%"));
        // Aberto, o volume não muda a largura nem tira o som do lugar.
        let (aberto, wn) = partes(Canto { musica: Some(&musica), timer: Some(&timer), nivel: true, ..so(&s) }, &letras, false);
        let (som, nivel) = (aberto[aberto.len() - 2], aberto[aberto.len() - 1]);
        assert!(wn == w && v.contains(&som) && nivel.0 == Parte::Nivel && nivel.1.right() == v[10].1.right());
        let a = nivel.1;
        assert_eq!([a.x, a.cx(), a.right()].map(|x| (nivel_em(x, a, false) * 100.0).round()), [0.0, 50.0, 100.0]);
        assert_eq!(nivel_em(a.x, a, true), 1.0);
        // Presa nos ícones, só a hora, no meio.
        for presa in [false, true] {
            let (h, w) = so_a_hora(v.clone(), presa);
            assert_eq!((h.len(), h.last().unwrap().1.cx()), (if presa { 1 } else { 2 }, w / 2.0));
        }
        let zoom = || vec![Quem { id: "zoom".into(), nome: "Zoom".into() }];
        s.camera = zoom();
        s.microfone = Some(Microfone { quem: zoom(), mudo: false });
        s.teclado = Some(Teclado { atual: 1, todos: ["PT", "EN"].map(|x| Escrita { id: 0, sigla: x.into(), nome: x.to_lowercase() }).into() });
        assert_eq!(partes(so(&s), &letras, false).0[1..5].iter().map(|p| p.0).collect::<Vec<_>>(), [Parte::Microfone, Parte::Camera, Parte::Uso, Parte::Teclado]);
        assert_eq!([Parte::Microfone, Parte::Teclado].map(|p| dica(p, so(&s)).unwrap()), ["Microfone em uso: Zoom. Clique para calar", "en"]);
        s.uso = Uso { processador: 0.12, memoria: 0.6 };
        assert_eq!(dica(Parte::Uso, so(&s)).as_deref(), Some("Processador 12%, memória 60%"));
    }
    #[test]
    fn so_a_figura_branca_ganha_placa() {
        let faz = |px: &[[u8; 4]]| quase_branca(&Imagem { largura: px.len() as u32, altura: 1, bgra: px.concat() });
        assert!(faz(&[[255; 4], [180; 4], [0; 4], [250, 250, 250, 255]]));
        assert!(!faz(&[[255; 4], [200, 60, 20, 255]]));
        assert!(!faz(&[[0; 4]]));
    }
}
