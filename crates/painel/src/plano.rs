//! Onde fica cada peça do painel. Só contas, em pixels lógicos: a cena compara um plano com o anterior e
//! repinta apenas o que mudou.
use crate::calendario::Mes;
use crate::Aba;
use doca_idioma::{t, tf};
use doca_tipos::{Aviso, Controles, IconeBandeja, Imagem};
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_shapes::color::{accent_bgra, Color};
use smooth_shapes::{rect, Rect};
use std::sync::Arc;

pub const LARGURA: f32 = 372.0;
pub const RAIO: f32 = 22.0;
const M: f32 = 14.0;
const W: f32 = LARGURA - 2.0 * M;
const ABAS: Rect = rect(M, M, W, 34.0);
const TOPO: f32 = M + 34.0 + 10.0;
const VAO: f32 = 8.0;
const RODAPE: f32 = 54.0;
const PROGRAMA: f32 = 46.0;
/// Meia linha a mais mostra que há o que rolar.
const PROGRAMAS: f32 = 5.0;
const CELULA: f32 = 30.0;
const POR_LINHA: usize = 10;
pub const TEXTO_AVISO: f32 = 12.5;

pub const ATALHOS: [(char, &str, &str); 2] = [('\u{E7F4}', "Tela", "ms-settings:display"), ('\u{E713}', "Configurações", "ms-settings:")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemFio {
    Wifi,
    Bluetooth,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ctl {
    Volume,
    Microfone,
    Brilho,
    Tempo,
    Programa(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Id {
    Aba(Aba),
    Cartao(u8),
    Secao(u8),
    Musica,
    Anterior,
    Tocar,
    Proxima,
    Ctl(Ctl),
    /// O número ao lado de um controle.
    Valor(Ctl),
    Duracao,
    Mudo,
    SaidaAtual,
    Saida(String),
    MudoMicrofone,
    EntradaAtual,
    Entrada(String),
    Sol,
    /// Liga e desliga o rádio, e a lista do que há nele.
    Ligar(SemFio),
    Abrir(SemFio),
    /// Pelo nome.
    Rede(String),
    Aparelho(String),
    Mais(SemFio),
    PermitirLocal,
    Programa(String),
    MudoPrograma(String),
    Icone(String),
    Atalho(usize),
    Mes,
    MesAntes,
    MesDepois,
    Semana,
    Dias,
    Limpar,
    Grupo(String),
    Aviso(u32),
    Tirar(u32),
    Recado,
    Permitir,
}

/// Compara primeiro o endereço, que quase sempre basta.
#[derive(Clone, Debug)]
pub struct Foto(pub Option<Arc<Imagem>>);
impl PartialEq for Foto {
    fn eq(&self, o: &Foto) -> bool {
        match (&self.0, &o.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            (None, None) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tom {
    Texto,
    Suave,
    Fraco,
}

/// Tudo de que a pintura de uma peça depende.
#[derive(Clone, Debug, PartialEq)]
pub enum Desenho {
    /// Só recebe o ponteiro; quem pinta é a cena.
    Nada,
    Cartao,
    CartaoCor(Color),
    Secao(String),
    Texto(String, Align, Tom),
    Glifo(char, f32, Tom),
    Musica {
        titulo: String,
        artista: String,
        capa: Foto,
    },
    Deslizante {
        valor: f32,
        apagado: bool,
        fino: bool,
        cor: Option<Color>,
    },
    /// `None` é a linha que abre a lista.
    Saida {
        nome: String,
        ativa: Option<bool>,
        aberta: bool,
        entrada: bool,
    },
    Programa {
        nome: String,
        icone: Foto,
    },
    Icone {
        nome: String,
        icone: Foto,
    },
    Atalho(usize),
    Chave {
        glifo: char,
        ligado: bool,
    },
    Radio {
        nome: &'static str,
        estado: String,
        aberta: bool,
    },
    Linha {
        glifo: char,
        nome: String,
        detalhe: &'static str,
        ativa: bool,
    },
    Titulo(String),
    Semana(u32),
    Dias {
        mes: Mes,
        hoje: (Mes, u32),
        inicio: u32,
    },
    Grupo {
        nome: String,
        quantos: usize,
    },
    Aviso {
        titulo: String,
        texto: String,
        hora: String,
    },
    Recado(char, &'static str),
    Botao(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zona {
    Fixa,
    /// O miolo, que só rola se o painel não couber no monitor.
    Corpo,
    /// Os programas ou as notificações, dentro do miolo.
    Lista,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Peca {
    pub id: Id,
    pub zona: Zona,
    /// Na horizontal, do painel; na vertical, do conteúdo da zona.
    pub area: Rect,
    pub desenho: Desenho,
    /// O canto do realce, se responde à pessoa.
    pub alvo: Option<f32>,
}

/// Uma área que rola: onde ela aparece dentro da zona de fora e a altura do que tem dentro.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vista {
    pub y: f32,
    pub h: f32,
    pub total: f32,
}
impl Vista {
    pub fn sobra(&self) -> f32 {
        (self.total - self.h).max(0.0)
    }
    /// A rolagem que mostra de `y` a `y + h`, mexendo o mínimo.
    pub fn mostrar(&self, rol: f32, y: f32, h: f32) -> f32 {
        const RESPIRO: f32 = 10.0;
        rol.max(y + h + RESPIRO - self.h).min(y - RESPIRO).clamp(0.0, self.sobra())
    }
    /// Começo e tamanho do indicador, se há o que rolar.
    pub fn barra(&self, rol: f32) -> Option<(f32, f32)> {
        let livre = self.h - 8.0;
        let t = (livre * self.h / self.total.max(1.0)).max(24.0).min(livre);
        (self.sobra() > 0.5).then(|| (4.0 + (livre - t) * rol / self.sobra(), t))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plano {
    pub altura: f32,
    pub pecas: Vec<Peca>,
    pub corpo: Vista,
    pub lista: Vista,
}

/// Quanto cada zona está rolada: corpo e lista.
pub type Rolagem = (f32, f32);

impl Plano {
    /// Quanto somar ao `y` de uma peça da zona para chegar ao painel.
    pub fn desloca(&self, z: Zona, r: Rolagem) -> f32 {
        match z {
            Zona::Fixa => 0.0,
            Zona::Corpo => self.corpo.y - r.0,
            Zona::Lista => self.corpo.y - r.0 + self.lista.y - r.1,
        }
    }
    /// A zona que rola sob o ponto, a de dentro primeiro.
    pub fn zona_em(&self, y: f32, r: Rolagem) -> Zona {
        let dentro = |j: Vista, y: f32| y >= j.y && y < j.y + j.h;
        if !dentro(self.corpo, y) {
            Zona::Fixa
        } else if dentro(self.lista, y - self.corpo.y + r.0) {
            Zona::Lista
        } else {
            Zona::Corpo
        }
    }
    /// O que responde no ponto. As peças de cima vêm depois.
    pub fn em(&self, x: f32, y: f32, r: Rolagem) -> Option<&Peca> {
        let z = self.zona_em(y, r);
        let y = y - self.desloca(z, r);
        self.pecas.iter().rev().find(|p| p.zona == z && p.alvo.is_some() && p.area.contains(x, y))
    }
    pub fn peca(&self, id: &Id) -> Option<&Peca> {
        self.pecas.iter().find(|p| p.id == *id)
    }
    /// O próximo alvo na ordem de leitura, dando a volta.
    pub fn seguinte(&self, atual: Option<&Id>, volta: bool) -> Option<Id> {
        let v: Vec<&Id> = self.pecas.iter().filter(|p| p.alvo.is_some()).map(|p| &p.id).collect();
        let n = v.len();
        let i = match atual.and_then(|a| v.iter().position(|i| *i == a)) {
            _ if n == 0 => return None,
            Some(i) if volta => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None if volta => n - 1,
            None => 0,
        };
        Some(v[i].clone())
    }
    /// O alvo mais próximo na direção de uma seta.
    pub fn vizinho(&self, atual: &Id, dx: f32, dy: f32) -> Option<Id> {
        let meio = |p: &Peca| {
            let (x, y) = p.area.center_point();
            (x, y + self.desloca(p.zona, (0.0, 0.0)))
        };
        let (x, y) = meio(self.peca(atual)?);
        let custo = |p: &Peca| {
            let (px, py) = meio(p);
            let frente = (px - x) * dx + (py - y) * dy;
            let lado = ((px - x) * dy).abs() + ((py - y) * dx).abs();
            // Na horizontal só vale quem está na mesma linha.
            (frente > 4.0 && (dx == 0.0 || lado < 14.0)).then_some(frente + lado * 0.35)
        };
        self.pecas.iter().filter(|p| p.alvo.is_some() && p.id != *atual).filter_map(|p| Some((custo(p)?, p))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|p| p.1.id.clone())
    }
}

/// Raio do botão de um controle deslizante.
pub fn botao(fino: bool) -> f32 {
    if fino {
        6.0
    } else {
        8.5
    }
}
/// O valor com o meio do botão em `x`: ele nunca sai da área.
pub fn valor_em(a: Rect, fino: bool, x: f32) -> f32 {
    let r = botao(fino);
    ((x - a.x - r) / (a.w - 2.0 * r).max(1.0)).clamp(0.0, 1.0)
}
pub fn x_de(a: Rect, fino: bool, valor: f32) -> f32 {
    let r = botao(fino);
    a.x + r + (a.w - 2.0 * r) * valor.clamp(0.0, 1.0)
}

pub fn relogio(s: f32) -> String {
    let s = s.max(0.0) as u32;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

#[derive(Default)]
pub struct Dados {
    pub controles: Controles,
    pub bandeja: Vec<IconeBandeja>,
    /// `None`: o Windows não deixou.
    pub avisos: Option<Vec<Aviso>>,
}

/// O que não vem de fora: o que a pessoa abriu e o relógio.
pub struct Modo {
    pub saidas: bool,
    pub entradas: bool,
    pub sem_fio: Option<SemFio>,
    pub mes: Mes,
    pub hoje: (Mes, u32),
    pub inicio: u32,
    /// Da música, em segundos.
    pub posicao: f32,
}

struct Obra {
    pecas: Vec<Peca>,
    zona: Zona,
    y: f32,
}
impl Obra {
    fn poe(&mut self, id: Id, area: Rect, desenho: Desenho) {
        self.pecas.push(Peca { id, zona: self.zona, area, desenho, alvo: None });
    }
    fn alvo(&mut self, id: Id, area: Rect, raio: f32, desenho: Desenho) {
        self.pecas.push(Peca { id, zona: self.zona, area, desenho, alvo: Some(raio) });
    }
    fn cartao(&mut self, n: u8, h: f32) -> f32 {
        self.cartao_cor(n, h, None)
    }
    fn cartao_cor(&mut self, n: u8, h: f32, cor: Option<Color>) -> f32 {
        let y = self.y;
        self.poe(Id::Cartao(n), rect(M, y, W, h), cor.map_or(Desenho::Cartao, Desenho::CartaoCor));
        self.y += h + VAO;
        y
    }
    fn secao(&mut self, n: u8, nome: &str) {
        self.y += 2.0;
        self.poe(Id::Secao(n), rect(M + 6.0, self.y, W - 110.0, 20.0), Desenho::Secao(nome.into()));
        self.y += 24.0;
    }
    fn cento(&mut self, c: Ctl, v: f32, direita: f32, y: f32, h: f32) {
        self.poe(Id::Valor(c), rect(direita - 40.0, y, 40.0, h), Desenho::Texto(format!("{}%", (v * 100.0).round()), Align::Right, Tom::Suave));
    }
}

/// O alto-falante conforme o nível.
fn som(nivel: f32, mudo: bool) -> char {
    match nivel {
        _ if mudo => '\u{E74F}',
        n if n < 0.005 => '\u{E992}',
        n if n < 0.34 => '\u{E993}',
        n if n < 0.67 => '\u{E994}',
        _ => '\u{E995}',
    }
}

/// Monta com a lista à vontade e, se passar de `maximo`, tira dela o que falta, até um mínimo; o resto rola.
fn cabe(maximo: f32, minimo: f32, monta: impl Fn(f32) -> (Obra, Vista), rodape: f32) -> (Obra, Vista, Vista) {
    let (mut o, mut lista) = monta(f32::MAX);
    let livre = maximo - TOPO - rodape;
    let passa = o.y - VAO - livre;
    if passa > 0.0 && lista.h > minimo {
        (o, lista) = monta((lista.h - passa).max(minimo));
    }
    let total = (o.y - VAO).max(0.0);
    let corpo = Vista { y: TOPO, h: total.min(livre).max(0.0), total };
    (o, lista, corpo)
}

fn abas() -> Vec<Peca> {
    let meio = ABAS.w / 2.0;
    [(Aba::Controles, 0.0), (Aba::Avisos, meio)]
        .map(|(a, x)| Peca { id: Id::Aba(a), zona: Zona::Fixa, area: rect(ABAS.x + x, ABAS.y, meio, ABAS.h).inset(3.0, 3.0), desenho: Desenho::Nada, alvo: Some(9.0) })
        .into()
}
pub fn poco() -> Rect {
    ABAS
}

/// `maximo` é a altura que o monitor deixa. `mao` diz o valor de quem está sendo mexido.
pub fn controles(d: &Dados, m: &Modo, mao: &dyn Fn(&Ctl) -> Option<f32>, maximo: f32) -> Plano {
    let c = &d.controles;
    let (linhas, rodape) = (d.bandeja.len().div_ceil(POR_LINHA), if maximo > 0.0 { RODAPE + 10.0 + M } else { 0.0 });
    let monta = |vista: f32| {
        let mut o = Obra { pecas: abas(), zona: Zona::Corpo, y: 0.0 };
        if let Some(mu) = &c.musica {
            musica(&mut o, mu, m, mao);
        }
        sem_fio(&mut o, c, m);
        if c.volume.is_some() || !c.saidas.is_empty() {
            volume(&mut o, c, m, mao);
        }
        if c.microfone.is_some() || !c.entradas.is_empty() {
            microfone(&mut o, c, m, mao);
        }
        if let Some(b) = c.brilho {
            let v = mao(&Ctl::Brilho).unwrap_or(b);
            let y = o.cartao(3, 48.0);
            o.poe(Id::Sol, rect(M + 7.0, y + 7.0, 34.0, 34.0), Desenho::Glifo('\u{E706}', 17.0, Tom::Texto));
            deslizante(&mut o, Ctl::Brilho, y, v, false);
        }
        let mut lista = Vista::default();
        if !c.programas.is_empty() {
            o.secao(1, t("Programas"));
            let n = c.programas.len() as f32;
            let natural = if n > PROGRAMAS { PROGRAMAS + 0.5 } else { n } * PROGRAMA;
            lista = Vista { h: natural.min(vista), total: n * PROGRAMA, y: o.y + 3.0 };
            o.cartao(4, lista.h + 6.0);
            let y = std::mem::replace(&mut o.y, 0.0);
            o.zona = Zona::Lista;
            for p in &c.programas {
                programa(&mut o, p, mao);
            }
            (o.zona, o.y) = (Zona::Corpo, y);
        }
        if linhas > 0 {
            o.secao(2, t("Segundo plano"));
            let y = o.cartao(5, linhas as f32 * CELULA + 8.0) + 4.0;
            let w = (W - 8.0) / POR_LINHA as f32;
            for (i, b) in d.bandeja.iter().enumerate() {
                let a = rect(M + 4.0 + (i % POR_LINHA) as f32 * w, y + (i / POR_LINHA) as f32 * CELULA, w, CELULA).center(28.0, 28.0);
                // O primeiro nome da dica serve de letra quando não há ícone.
                o.alvo(Id::Icone(b.id.clone()), a, 8.0, Desenho::Icone { nome: b.dica.clone(), icone: Foto(b.icone.clone()) });
            }
        }
        (o, lista)
    };
    let (mut o, lista, corpo) = cabe(maximo, 2.0 * PROGRAMA, monta, rodape);
    let y = TOPO + corpo.h + 10.0;
    o.zona = Zona::Fixa;
    for (i, a) in rect(M, y, W, RODAPE).columns(ATALHOS.len(), VAO).into_iter().enumerate() {
        o.alvo(Id::Atalho(i), a, 12.0, Desenho::Atalho(i));
    }
    Plano { altura: y + RODAPE + M, pecas: o.pecas, corpo, lista }
}

fn deslizante(o: &mut Obra, c: Ctl, y: f32, v: f32, apagado: bool) {
    o.cento(c.clone(), v, M + W - 14.0, y, 48.0);
    o.alvo(Id::Ctl(c), rect(M + 46.0, y + 12.0, W - 46.0 - 58.0, 24.0), 12.0, Desenho::Deslizante { valor: v, apagado, fino: false, cor: None });
}

fn musica(o: &mut Obra, mu: &doca_tipos::Musica, m: &Modo, mao: &dyn Fn(&Ctl) -> Option<f32>) {
    let tem_tempo = mu.duracao > 0.0;
    let cor = mu.capa.as_deref().and_then(|i| accent_bgra(&i.bgra));
    let y = o.cartao_cor(1, if tem_tempo { 124.0 } else { 96.0 }, cor);
    o.poe(Id::Musica, rect(M + 12.0, y + 12.0, W - 24.0, 72.0), Desenho::Musica { titulo: mu.titulo.clone(), artista: mu.artista.clone(), capa: Foto(mu.capa.clone()) });
    // O desenho do botão, e não a borda dele, alinha com o título.
    let mut x = M + 84.0;
    let toca = if mu.tocando { '\u{F8AE}' } else { '\u{F5B0}' };
    for (id, g, t, pode) in [(Id::Anterior, '\u{F8AC}', 15.0, mu.pode_voltar), (Id::Tocar, toca, 20.0, true), (Id::Proxima, '\u{F8AD}', 15.0, mu.pode_avancar)] {
        let a = rect(x, y + 50.0, 38.0, 34.0);
        let d = Desenho::Glifo(g, t, if pode { Tom::Texto } else { Tom::Fraco });
        if pode {
            o.alvo(id, a, 10.0, d);
        } else {
            o.poe(id, a, d);
        }
        x += 42.0;
    }
    if tem_tempo {
        let v = mao(&Ctl::Tempo).unwrap_or(m.posicao / mu.duracao).clamp(0.0, 1.0);
        let (y, w) = (y + 92.0, if mu.duracao >= 3600.0 { 50.0 } else { 38.0 });
        o.poe(Id::Valor(Ctl::Tempo), rect(M + 12.0, y, w, 20.0), Desenho::Texto(relogio(v * mu.duracao), Align::Left, Tom::Suave));
        o.poe(Id::Duracao, rect(M + W - 12.0 - w, y, w, 20.0), Desenho::Texto(relogio(mu.duracao), Align::Right, Tom::Suave));
        o.alvo(Id::Ctl(Ctl::Tempo), rect(M + 12.0 + w, y, W - 24.0 - 2.0 * w, 20.0), 10.0, Desenho::Deslizante { valor: v, apagado: false, fino: true, cor });
    }
}

/// Um cartão para cada rádio, lado a lado, e a lista do que está aberto embaixo deles.
fn sem_fio(o: &mut Obra, c: &Controles, m: &Modo) {
    const LINHA: f32 = 34.0;
    let desligado = || t("Desligado").to_string();
    let wifi = c.wifi.as_ref().map(|w| {
        let estado = match &w.rede {
            _ if !w.ligado => desligado(),
            _ if w.conectando => t("Conectando…").into(),
            Some(r) => r.clone(),
            None => t("Sem conexão").into(),
        };
        (SemFio::Wifi, '\u{E701}', "Wi-Fi", w.ligado, estado)
    });
    let bluetooth = c.bluetooth.as_ref().map(|b| {
        let ligados: Vec<_> = b.aparelhos.iter().filter(|a| a.conectado).collect();
        let estado = match ligados.as_slice() {
            _ if !b.ligado => desligado(),
            [] => t("Ligado").into(),
            [um] => um.nome.clone(),
            v => tf("{} aparelhos", &[&v.len()]),
        };
        (SemFio::Bluetooth, '\u{E702}', "Bluetooth", b.ligado, estado)
    });
    let radios: Vec<_> = wifi.into_iter().chain(bluetooth).collect();
    if radios.is_empty() {
        return;
    }
    let y = o.y;
    let lugares = rect(M, y, W, 54.0).columns(radios.len(), VAO);
    for (i, (a, (qual, glifo, nome, ligado, estado))) in lugares.into_iter().zip(radios).enumerate() {
        o.poe(Id::Cartao(7 + i as u8), a, Desenho::Cartao);
        o.alvo(Id::Ligar(qual), rect(a.x + 9.0, y + 9.0, 36.0, 36.0), 18.0, Desenho::Chave { glifo, ligado });
        o.alvo(Id::Abrir(qual), rect(a.x + 50.0, y + 5.0, a.w - 55.0, 44.0), 10.0, Desenho::Radio { nome, estado, aberta: m.sem_fio == Some(qual) });
    }
    o.y += 54.0 + VAO;

    let mut linhas = vec![];
    match (m.sem_fio, &c.wifi, &c.bluetooth) {
        (Some(SemFio::Wifi), Some(w), _) => {
            for r in w.redes.iter().flatten().filter(|_| w.ligado) {
                let detalhe = match r {
                    r if r.conectada => t("Conectada"),
                    r if r.perfil.is_some() => t("Conhecida"),
                    r if r.segura => t("Com senha"),
                    _ => t("Aberta"),
                };
                let glifo = ['\u{E872}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'][r.sinal.min(4) as usize];
                linhas.push((Id::Rede(r.nome.clone()), true, Desenho::Linha { glifo, nome: r.nome.clone(), detalhe, ativa: r.conectada }));
            }
            if w.redes.is_none() {
                linhas.push((Id::PermitirLocal, true, Desenho::Linha { glifo: '\u{E819}', nome: t("Permitir ver as redes em volta").into(), detalhe: "", ativa: false }));
            }
        }
        (Some(SemFio::Bluetooth), _, Some(b)) => {
            for a in b.aparelhos.iter().filter(|_| b.ligado) {
                let detalhe = match a {
                    a if a.conectado => t("Conectado"),
                    a if a.de_som => t("Conectar"),
                    _ => t("Pareado"),
                };
                let glifo = if a.de_som { '\u{E7F6}' } else { '\u{E702}' };
                linhas.push((Id::Aparelho(a.id.clone()), a.de_som, Desenho::Linha { glifo, nome: a.nome.clone(), detalhe, ativa: a.conectado }));
            }
        }
        _ => return,
    }
    let qual = m.sem_fio.unwrap_or(SemFio::Wifi);
    linhas.push((Id::Mais(qual), true, Desenho::Linha { glifo: '\u{E713}', nome: t("Mais opções").into(), detalhe: "", ativa: false }));
    let y = o.cartao(9, linhas.len() as f32 * LINHA + 12.0) + 6.0;
    for (i, (id, responde, desenho)) in linhas.into_iter().enumerate() {
        let a = rect(M + 6.0, y + i as f32 * LINHA, W - 12.0, LINHA);
        if responde {
            o.alvo(id, a, 10.0, desenho);
        } else {
            o.poe(id, a, desenho);
        }
    }
}

fn volume(o: &mut Obra, c: &Controles, m: &Modo, mao: &dyn Fn(&Ctl) -> Option<f32>) {
    dispositivo(o, 2, c.volume, &c.saidas, m.saidas, false, Ctl::Volume, Id::Mudo, Id::SaidaAtual, Id::Saida, t("Escolher a saída de som"), som, mao);
}

fn microfone(o: &mut Obra, c: &Controles, m: &Modo, mao: &dyn Fn(&Ctl) -> Option<f32>) {
    let glifo = |_: f32, mudo: bool| if mudo { '\u{EC54}' } else { '\u{E720}' };
    dispositivo(o, 6, c.microfone, &c.entradas, m.entradas, true, Ctl::Microfone, Id::MudoMicrofone, Id::EntradaAtual, Id::Entrada, t("Escolher o microfone"), glifo, mao);
}

#[allow(clippy::too_many_arguments)]
fn dispositivo(
    o: &mut Obra,
    cartao: u8,
    vol: Option<doca_tipos::Volume>,
    lista: &[doca_tipos::Saida],
    aberta: bool,
    entrada: bool,
    ctl: Ctl,
    mudo: Id,
    atual_id: Id,
    item_id: fn(String) -> Id,
    vazio: &str,
    glifo: fn(f32, bool) -> char,
    mao: &dyn Fn(&Ctl) -> Option<f32>,
) {
    const LINHA: f32 = 34.0;
    let abertas = if aberta { lista.len() as f32 } else { 0.0 };
    let (som_h, lista_h) = (if vol.is_some() { 48.0 } else { 6.0 }, if lista.is_empty() { 0.0 } else { LINHA * (1.0 + abertas) + 6.0 });
    let y = o.cartao(cartao, som_h + lista_h);
    if let Some(v) = vol {
        let nivel = mao(&ctl).unwrap_or(v.nivel);
        o.alvo(mudo, rect(M + 7.0, y + 7.0, 34.0, 34.0), 10.0, Desenho::Glifo(glifo(nivel, v.mudo), 17.0, Tom::Texto));
        deslizante(o, ctl, y, nivel, v.mudo);
    }
    if lista.is_empty() {
        return;
    }
    let mut linha = rect(M + 6.0, y + som_h, W - 12.0, LINHA);
    let atual = lista.iter().find(|s| s.ativa).map_or(vazio, |s| &s.nome);
    o.alvo(atual_id, linha, 10.0, Desenho::Saida { nome: atual.into(), ativa: None, aberta, entrada });
    if aberta {
        for s in lista {
            linha.y += LINHA;
            o.alvo(item_id(s.id.clone()), linha, 10.0, Desenho::Saida { nome: s.nome.clone(), ativa: Some(s.ativa), aberta: false, entrada });
        }
    }
}

fn programa(o: &mut Obra, p: &doca_tipos::SomPrograma, mao: &dyn Fn(&Ctl) -> Option<f32>) {
    let (y, c) = (o.y, Ctl::Programa(p.id.clone()));
    let v = mao(&c).unwrap_or(p.nivel);
    let direita = M + W - 52.0;
    o.poe(Id::Programa(p.id.clone()), rect(M + 12.0, y + 3.0, direita - 40.0 - M - 12.0, 40.0), Desenho::Programa { nome: p.nome.clone(), icone: Foto(p.icone.clone()) });
    o.cento(c.clone(), v, direita, y + 4.0, 18.0);
    o.alvo(Id::Ctl(c), rect(M + 47.0, y + 22.0, direita + 5.0 - M - 47.0, 18.0), 9.0, Desenho::Deslizante { valor: v, apagado: p.mudo, fino: true, cor: None });
    o.alvo(Id::MudoPrograma(p.id.clone()), rect(M + W - 42.0, y + 8.0, 30.0, 30.0), 9.0, Desenho::Glifo(som(v, p.mudo), 15.0, if p.mudo { Tom::Fraco } else { Tom::Texto }));
    o.y += PROGRAMA;
}

/// Larguras do texto e do título de um aviso.
pub const AVISO: (f32, f32) = (W - 28.0, W - 28.0 - 84.0);

pub fn avisos(d: &Dados, m: &Modo, letras: &Shared, maximo: f32) -> Plano {
    let grupos = d.avisos.as_deref().map(agrupar).unwrap_or_default();
    let tres_linhas = letras.measure("Ág", TEXTO_AVISO, 400, None).1 * 3.0;
    let monta = |vista: f32| {
        let mut o = Obra { pecas: abas(), zona: Zona::Corpo, y: 0.0 };
        calendario(&mut o, m, letras);
        let mut lista = Vista::default();
        if d.avisos.is_none() {
            let y = o.cartao(2, 138.0);
            o.poe(Id::Recado, rect(M + 10.0, y + 14.0, W - 20.0, 66.0), Desenho::Recado('\u{E7BA}', t("O Windows não deixou ler as notificações")));
            let w = letras.measure(t("Abrir configurações"), 12.5, 600, None).0.ceil() + 30.0;
            o.alvo(Id::Permitir, rect(M, y + 90.0, W, 32.0).center(w, 32.0), 10.0, Desenho::Botao(t("Abrir configurações")));
        } else if grupos.is_empty() {
            let y = o.cartao(2, 92.0);
            o.poe(Id::Recado, rect(M + 10.0, y + 12.0, W - 20.0, 66.0), Desenho::Recado('\u{EA8F}', t("Nenhuma notificação")));
        } else {
            o.secao(1, t("Notificações"));
            let w = letras.measure(t("Limpar tudo"), 12.0, 600, None).0.ceil() + 20.0;
            o.alvo(Id::Limpar, rect(M + W - w, o.y - 26.0, w, 24.0), 8.0, Desenho::Texto(t("Limpar tudo").into(), Align::Center, Tom::Suave));
            let y = std::mem::replace(&mut o.y, 0.0);
            o.zona = Zona::Lista;
            for (nome, app, v) in &grupos {
                o.poe(Id::Grupo(app.to_string()), rect(M + 4.0, o.y, W - 8.0, 26.0), Desenho::Grupo { nome: nome.to_string(), quantos: v.len() });
                o.y += 28.0;
                v.iter().for_each(|a| aviso(&mut o, a, letras, tres_linhas));
                o.y += 6.0;
            }
            let total = o.y - 6.0 - 6.0;
            lista = Vista { y, h: total.min(vista), total };
            (o.zona, o.y) = (Zona::Corpo, y + lista.h + VAO);
        }
        (o, lista)
    };
    let (o, lista, corpo) = cabe(maximo, 150.0, monta, M);
    Plano { altura: TOPO + corpo.h + M, pecas: o.pecas, corpo, lista }
}

fn calendario(o: &mut Obra, m: &Modo, letras: &Shared) {
    let y = o.cartao(1, 236.0);
    let nome = m.mes.nome();
    let w = letras.measure(&nome, 14.0, 600, None).0.ceil() + 20.0;
    o.alvo(Id::Mes, rect(M + 7.0, y + 7.0, w, 30.0), 9.0, Desenho::Titulo(nome));
    for (id, g, x) in [(Id::MesAntes, '\u{E70E}', 70.0), (Id::MesDepois, '\u{E70D}', 38.0)] {
        o.alvo(id, rect(M + W - x, y + 7.0, 30.0, 30.0), 9.0, Desenho::Glifo(g, 11.0, Tom::Texto));
    }
    o.poe(Id::Semana, rect(M + 8.0, y + 40.0, W - 16.0, 18.0), Desenho::Semana(m.inicio));
    o.poe(Id::Dias, rect(M + 8.0, y + 60.0, W - 16.0, 168.0), Desenho::Dias { mes: m.mes, hoje: m.hoje, inicio: m.inicio });
}

fn aviso(o: &mut Obra, a: &Aviso, letras: &Shared, tres_linhas: f32) {
    let (titulo, texto) = if a.titulo.trim().is_empty() { (&a.texto, "") } else { (&a.titulo, a.texto.trim()) };
    let alto = if texto.is_empty() { 0.0 } else { letras.measure(texto, TEXTO_AVISO, 400, Some(AVISO.0)).1.min(tres_linhas).ceil() + 2.0 };
    let area = rect(M, o.y, W, 38.0 + alto);
    o.alvo(Id::Aviso(a.id), area, 14.0, Desenho::Aviso { titulo: titulo.trim().into(), texto: texto.into(), hora: a.hora.clone() });
    o.alvo(Id::Tirar(a.id), rect(area.right() - 33.0, o.y + 6.0, 26.0, 26.0), 8.0, Desenho::Glifo('\u{E711}', 9.5, Tom::Suave));
    o.y += area.h + 6.0;
}

/// Por app, na ordem em que cada um aparece: nome, app e os avisos dele.
fn agrupar(v: &[Aviso]) -> Vec<(&str, &str, Vec<&Aviso>)> {
    let mut g: Vec<(&str, &str, Vec<&Aviso>)> = vec![];
    for a in v {
        match g.iter_mut().find(|g| g.1 == a.app) {
            Some(g) => g.2.push(a),
            None => g.push((&a.nome, &a.app, vec![a])),
        }
    }
    g
}

#[cfg(test)]
mod testes {
    use super::*;
    use doca_tipos::*;

    fn modo() -> Modo {
        let mes = Mes { ano: 2026, mes: 12 };
        Modo { saidas: false, entradas: false, sem_fio: None, mes, hoje: (mes, 25), inicio: 0, posicao: 30.0 }
    }
    fn dados(programas: usize) -> Dados {
        let programas = (0..programas).map(|i| SomPrograma { id: i.to_string(), nome: "P".into(), icone: None, nivel: 0.5, mudo: false }).collect();
        let musica = Musica { titulo: "T".into(), artista: "A".into(), capa: None, tocando: true, posicao: 30.0, duracao: 120.0, pode_voltar: false, pode_avancar: true };
        let saidas = ["a", "b", "c"].map(|s| Saida { id: s.into(), nome: s.into(), ativa: s == "a" }).into();
        let entradas = ["m1", "m2"].map(|s| Saida { id: s.into(), nome: s.into(), ativa: s == "m1" }).into();
        Dados {
            controles: Controles {
                saidas,
                entradas,
                programas,
                volume: Some(Volume { nivel: 0.4, mudo: false }),
                microfone: Some(Volume { nivel: 0.8, mudo: false }),
                brilho: Some(0.7),
                musica: Some(musica),
                wifi: Some(Wifi {
                    ligado: true,
                    conectando: false,
                    rede: Some("casa".into()),
                    redes: Some(vec![RedeWifi { nome: "casa".into(), perfil: Some("casa".into()), sinal: 4, conectada: true, segura: true }]),
                }),
                bluetooth: Some(Bluetooth { ligado: true, aparelhos: [("f", true), ("m", false)].map(|(id, de_som)| Aparelho { id: id.into(), nome: id.into(), conectado: false, de_som }).into() }),
            },
            bandeja: (0..POR_LINHA + 2).map(|i| IconeBandeja { id: i.to_string(), dica: "D".into(), icone: None }).collect(),
            avisos: Some(vec![]),
        }
    }
    fn aviso(id: u32, app: &str, texto: &str) -> Aviso {
        Aviso { id, app: app.into(), nome: app.into(), titulo: "Oi".into(), texto: texto.into(), hora: "14:32".into() }
    }
    const NADA: &dyn Fn(&Ctl) -> Option<f32> = &|_| None;
    fn confere(p: &Plano, maximo: f32) {
        assert!(p.altura <= maximo + 0.01, "{} > {maximo}", p.altura);
        assert!(p.corpo.h >= 0.0 && p.corpo.y + p.corpo.h <= p.altura);
        for a in &p.pecas {
            assert!(a.area.x >= M - 0.01 && a.area.right() <= LARGURA - M + 0.01, "{a:?}");
            let fim = [p.altura, p.corpo.total, p.lista.total][a.zona as usize];
            assert!(a.area.y >= 0.0 && a.area.bottom() <= fim + 0.01, "{a:?}");
        }
        let mut ids: Vec<_> = p.pecas.iter().map(|p| format!("{:?}", p.id)).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), p.pecas.len());
    }

    #[test]
    fn some_o_que_nao_existe() {
        let mut d = dados(2);
        let p = controles(&d, &modo(), NADA, 2000.0);
        confere(&p, 2000.0);
        assert!(p.peca(&Id::Musica).is_some() && p.peca(&Id::Ctl(Ctl::Brilho)).is_some());
        assert!(p.peca(&Id::Anterior).unwrap().alvo.is_none());
        assert_eq!(p.corpo.sobra() + p.lista.sobra(), 0.0);
        (d.controles.musica, d.controles.brilho) = (None, None);
        let q = controles(&d, &modo(), NADA, 2000.0);
        assert!(q.peca(&Id::Musica).is_none() && q.peca(&Id::Ctl(Ctl::Brilho)).is_none() && q.altura < p.altura);
        let vazio = controles(&Dados::default(), &modo(), NADA, 2000.0);
        confere(&vazio, 2000.0);
        assert_eq!(vazio.pecas.len(), 2 + 2);
    }
    #[test]
    fn listas_sem_fio() {
        let d = dados(1);
        let fechado = controles(&d, &modo(), NADA, 2000.0);
        let aberto = |qual| controles(&d, &Modo { sem_fio: Some(qual), ..modo() }, NADA, 2000.0);
        let (w, b) = (aberto(SemFio::Wifi), aberto(SemFio::Bluetooth));
        confere(&w, 2000.0);
        confere(&b, 2000.0);
        assert_eq!((w.altura - fechado.altura, b.altura - fechado.altura), (2.0 * 34.0 + 20.0, 3.0 * 34.0 + 20.0));
        assert!(b.peca(&Id::Aparelho("f".into())).unwrap().alvo.is_some() && b.peca(&Id::Aparelho("m".into())).unwrap().alvo.is_none(), "só o de som se conecta daqui");
        let sem_local = Dados { controles: Controles { wifi: Some(Wifi { redes: None, ..d.controles.wifi.clone().unwrap() }), ..Default::default() }, ..Default::default() };
        assert!(controles(&sem_local, &Modo { sem_fio: Some(SemFio::Wifi), ..modo() }, NADA, 2000.0).peca(&Id::PermitirLocal).is_some());
    }
    #[test]
    fn nunca_passa_do_monitor() {
        let mut m = modo();
        m.saidas = true;
        for maximo in [300.0, 480.0, 640.0, 800.0, 1200.0] {
            confere(&controles(&dados(12), &m, NADA, maximo), maximo);
        }
        let p = controles(&dados(12), &modo(), NADA, 2000.0);
        assert_eq!((p.lista.h, p.lista.total), (5.5 * PROGRAMA, 12.0 * PROGRAMA));
        // Primeiro encolhe a lista; só depois rola o miolo.
        let q = controles(&dados(12), &modo(), NADA, p.altura - 100.0);
        assert!(q.corpo.sobra() < 0.01 && (q.lista.h - (p.lista.h - 100.0)).abs() < 0.01);
    }
    #[test]
    fn lista_de_saidas_abre_no_lugar() {
        let (d, mut m) = (dados(1), modo());
        let antes = controles(&d, &m, NADA, 2000.0).altura;
        m.saidas = true;
        let p = controles(&d, &m, NADA, 2000.0);
        assert_eq!(p.altura - antes, 3.0 * 34.0);
        assert_eq!(p.peca(&Id::Saida("b".into())).unwrap().desenho, Desenho::Saida { nome: "b".into(), ativa: Some(false), aberta: false, entrada: false });
        m.entradas = true;
        let q = controles(&d, &m, NADA, 2000.0);
        assert_eq!(q.altura - p.altura, 2.0 * 34.0);
        assert_eq!(q.peca(&Id::Entrada("m2".into())).unwrap().desenho, Desenho::Saida { nome: "m2".into(), ativa: Some(false), aberta: false, entrada: true });
        assert!(q.peca(&Id::Ctl(Ctl::Microfone)).unwrap().area.y > q.peca(&Id::Ctl(Ctl::Volume)).unwrap().area.y);
    }
    #[test]
    fn controle_ida_e_volta() {
        let a = rect(50.0, 0.0, 200.0, 20.0);
        for fino in [true, false] {
            for v in [0.0, 0.25, 0.5, 1.0] {
                assert!((valor_em(a, fino, x_de(a, fino, v)) - v).abs() < 1e-5);
            }
            assert_eq!((valor_em(a, fino, -900.0), valor_em(a, fino, 900.0)), (0.0, 1.0));
            assert!(x_de(a, fino, 1.0) + botao(fino) <= a.right() && x_de(a, fino, 0.0) - botao(fino) >= a.x);
        }
        // Quem está na mão vale mais que o estado.
        let p = controles(&dados(1), &modo(), &|c| (*c == Ctl::Volume).then_some(0.9), 2000.0);
        assert!(matches!(p.peca(&Id::Ctl(Ctl::Volume)).unwrap().desenho, Desenho::Deslizante { valor: 0.9, .. }));
    }
    #[test]
    fn rolagem() {
        let j = Vista { y: 0.0, h: 100.0, total: 300.0 };
        assert_eq!(j.sobra(), 200.0);
        assert_eq!(j.mostrar(0.0, 20.0, 30.0), 0.0);
        assert_eq!(j.mostrar(0.0, 150.0, 40.0), 100.0);
        assert_eq!(j.mostrar(200.0, 40.0, 40.0), 30.0);
        assert_eq!(j.mostrar(0.0, 280.0, 20.0), 200.0);
        let (a, t) = j.barra(0.0).unwrap();
        let (b, _) = j.barra(200.0).unwrap();
        assert!(a == 4.0 && (b + t - 96.0).abs() < 0.01);
        assert_eq!(Vista { h: 100.0, total: 80.0, y: 0.0 }.barra(0.0), None);
    }
    #[test]
    fn acerto_respeita_a_rolagem() {
        let p = controles(&dados(12), &modo(), NADA, 2000.0);
        let y = p.corpo.y + p.lista.y + 23.0;
        let x = M + W - 27.0;
        assert_eq!(p.em(x, y, (0.0, 0.0)).unwrap().id, Id::MudoPrograma("0".into()));
        assert_eq!(p.em(x, y, (0.0, 3.0 * PROGRAMA)).unwrap().id, Id::MudoPrograma("3".into()));
        // O que está rolado para fora não responde por baixo do rodapé.
        let rodape = p.peca(&Id::Atalho(0)).unwrap().area;
        assert_eq!(p.em(rodape.cx(), rodape.cy(), (0.0, 0.0)).unwrap().id, Id::Atalho(0));
        assert_eq!(p.em(1.0, 1.0, (0.0, 0.0)), None);
    }
    #[test]
    fn teclado_anda_por_tudo() {
        let p = controles(&dados(2), &modo(), NADA, 2000.0);
        let mut vistos = vec![];
        let mut id = p.seguinte(None, false);
        while let Some(i) = id.filter(|i| !vistos.contains(i)) {
            id = p.seguinte(Some(&i), false);
            vistos.push(i);
        }
        assert_eq!(vistos.len(), p.pecas.iter().filter(|p| p.alvo.is_some()).count());
        assert_eq!(p.seguinte(Some(&vistos[0]), true).as_ref(), vistos.last());
        let icone = |i: u32| Id::Icone(i.to_string());
        assert_eq!(p.vizinho(&icone(0), 1.0, 0.0), Some(icone(1)));
        assert_eq!(p.vizinho(&icone(0), 0.0, 1.0), Some(icone(POR_LINHA as u32)));
        assert_eq!(p.vizinho(&Id::Atalho(0), 0.0, 1.0), None);
    }
    #[test]
    fn avisos_por_app() {
        let letras = smooth_compose::Gfx::fonts().unwrap();
        let mut d = Dados { avisos: Some(vec![aviso(1, "Correio", "curto"), aviso(2, "Agenda", ""), aviso(3, "Correio", &"longo ".repeat(200))]), ..Default::default() };
        let p = avisos(&d, &modo(), &letras, 2000.0);
        confere(&p, 2000.0);
        let ordem: Vec<_> = p.pecas.iter().filter_map(|p| if let Id::Aviso(i) = p.id { Some(i) } else { None }).collect();
        assert_eq!(ordem, [1, 3, 2]);
        let h = |i| p.peca(&Id::Aviso(i)).unwrap().area.h;
        assert!(h(2) < h(1) && h(1) < h(3) && h(3) < 100.0);
        // O X fica por cima do cartão.
        let x = p.peca(&Id::Tirar(1)).unwrap();
        assert_eq!(p.em(x.area.cx(), x.area.cy() + p.desloca(Zona::Lista, (0.0, 0.0)), (0.0, 0.0)).unwrap().id, Id::Tirar(1));
        d.avisos = Some((0..40).map(|i| aviso(i, "Correio", "x")).collect());
        let cheio = avisos(&d, &modo(), &letras, 700.0);
        confere(&cheio, 700.0);
        assert!(cheio.lista.sobra() > 0.0 && cheio.corpo.sobra() < 0.01);
        d.avisos = Some(vec![]);
        assert!(avisos(&d, &modo(), &letras, 700.0).peca(&Id::Permitir).is_none());
        d.avisos = None;
        assert!(avisos(&d, &modo(), &letras, 700.0).peca(&Id::Permitir).is_some());
    }
    #[test]
    fn relogio_da_musica() {
        assert_eq!([0.0, 61.9, 3725.0].map(relogio), ["0:00", "1:01", "1:02:05"]);
    }
    #[test]
    fn capa_colorida_tinge_cartao_da_musica() {
        let mut d = dados(1);
        assert_eq!(controles(&d, &modo(), NADA, 2000.0).peca(&Id::Cartao(1)).unwrap().desenho, Desenho::Cartao);
        d.controles.musica.as_mut().unwrap().capa = Some(Arc::new(Imagem { largura: 10, altura: 10, bgra: [40, 200, 30, 255].repeat(100) }));
        assert!(matches!(controles(&d, &modo(), NADA, 2000.0).peca(&Id::Cartao(1)).unwrap().desenho, Desenho::CartaoCor(_)));
    }
}
