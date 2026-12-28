//! O que está guardado, por quanto tempo, e o que a busca deixa ver. Sem nada de Windows além das letras.
use crate::segredo::{zerar_texto, Segredo};
use doca_idioma::{t, tf};
use doca_tipos::Edicao;
use std::time::{Duration, Instant};
use windows::Win32::Globalization::{NormalizationD, NormalizeString};

pub const MAX_ITENS: usize = 60;
pub const MAX_TOTAL: usize = 64 << 20;
pub const MAX_ITEM: usize = 16 << 20;
/// Milhares de caminhos: eles são lidos de novo a cada pintura e a cada letra da busca.
pub const MAX_LISTA: usize = 1 << 20;
/// O nome de arquivo mais comprido que o Windows aceita tem 255.
const MAX_NOME: usize = 255;
pub const VALIDADE: Duration = Duration::from_secs(8 * 3600);
/// shortcut: a busca só olha o começo de cada texto; aumentar se alguém procurar no fim de textos enormes.
const PROCURA: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    /// UTF-16, sem o zero do fim.
    Texto,
    Png,
    /// Um arquivo BMP: o CF_DIB começa depois dos 14 bytes do cabeçalho.
    Bmp,
    /// O CF_HDROP como veio.
    Arquivos,
}

pub struct Miniatura {
    pub largura: u32,
    pub altura: u32,
    pub bgra: Segredo,
}

pub struct Novo {
    pub tipo: Tipo,
    pub dados: Segredo,
    pub miniatura: Option<Miniatura>,
    /// Da imagem inteira.
    pub medida: (u32, u32),
}

pub struct Item {
    pub id: u64,
    pub novo: Novo,
    pub quando: Instant,
    pub fixado: bool,
}

impl Novo {
    pub fn bytes(&self) -> usize {
        self.dados.len() + self.miniatura.as_ref().map_or(0, |m| m.bgra.len())
    }
}

fn letras(b: &[u8]) -> impl Iterator<Item = char> + Clone + '_ {
    char::decode_utf16(b.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p))).map(|c| c.unwrap_or('\u{fffd}'))
}

/// Os caminhos de um DROPFILES. Vazio se ele não fizer sentido.
pub fn caminhos(b: &[u8]) -> Vec<String> {
    let numero = |i: usize| b.get(i..i + 4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]]));
    let (Some(em), Some(largo)) = (numero(0), numero(16)) else { return vec![] };
    let Some(lista) = b.get(em as usize..).filter(|_| em >= 20 && largo != 0) else { return vec![] };
    let ler = |p: &[[u8; 2]]| char::decode_utf16(p.iter().map(|p| u16::from_le_bytes(*p))).map(|c| c.unwrap_or('\u{fffd}')).collect();
    lista.as_chunks::<2>().0.split(|p| *p == [0, 0]).take_while(|p| !p.is_empty()).map(ler).collect()
}

fn nome(caminho: &str) -> &str {
    caminho.trim_end_matches('\\').rsplit('\\').next().filter(|n| !n.is_empty()).unwrap_or(caminho)
}

impl Item {
    /// Até duas linhas para mostrar; quem recebe apaga com `zerar_texto`.
    pub fn resumo(&self) -> String {
        match self.novo.tipo {
            Tipo::Texto => {
                let mut s = String::with_capacity(1024);
                let (mut linhas, mut nesta) = (0, 0);
                let mut resto = false;
                for c in letras(&self.novo.dados).take(4000) {
                    if c == '\n' || c == '\r' {
                        linhas += (nesta > 0) as usize;
                        nesta = 0;
                    } else if c.is_whitespace() || c.is_control() {
                        if nesta > 0 && !s.ends_with(' ') {
                            s.push(' ');
                        }
                    } else if linhas == 2 || s.len() > 240 {
                        resto = true;
                        break;
                    } else {
                        if nesta == 0 && linhas > 0 {
                            s.push('\n');
                        }
                        s.push(c);
                        nesta += 1;
                    }
                }
                if resto {
                    s.push('…');
                }
                s
            }
            Tipo::Arquivos => {
                let v = caminhos(&self.novo.dados);
                let curto = |s: &str| s.chars().take(MAX_NOME).collect::<String>();
                let s = match &v[..] {
                    [um] => {
                        let um = um.trim_end_matches('\\');
                        format!("{}\n{}", curto(nome(um)), curto(um[..um.len() - nome(um).len()].trim_end_matches('\\')))
                    }
                    _ => format!("{}\n{}", tf("{} arquivos", &[&v.len()]), v.iter().take(8).map(|c| curto(nome(c))).collect::<Vec<_>>().join(", ")),
                };
                v.into_iter().for_each(zerar_texto);
                s
            }
            Tipo::Png | Tipo::Bmp => format!("{}\n{} × {}", t("Imagem"), self.novo.medida.0, self.novo.medida.1),
        }
    }
    fn combina(&self, busca: &[char]) -> bool {
        match self.novo.tipo {
            Tipo::Texto => contem(letras(&self.novo.dados[..self.novo.dados.len().min(PROCURA * 2)]), busca),
            Tipo::Arquivos => caminhos(&self.novo.dados).into_iter().fold(false, |achou, c| {
                let achou = achou || contem(nome(&c).chars(), busca);
                zerar_texto(c);
                achou
            }),
            Tipo::Png | Tipo::Bmp => contem(t("Imagem").chars(), busca),
        }
    }
}

/// Minúscula e sem acento. `None` para um acento solto.
fn dobrar(c: char) -> Option<char> {
    if c.is_ascii() {
        return Some(c.to_ascii_lowercase());
    }
    if ('\u{300}'..='\u{36f}').contains(&c) {
        return None;
    }
    let (mut de, mut para) = ([0u16; 2], [0u16; 24]);
    let n = unsafe { NormalizeString(NormalizationD, c.encode_utf16(&mut de), Some(&mut para)) };
    let base = char::decode_utf16(para[..n.clamp(0, 24) as usize].iter().copied()).next().and_then(|c| c.ok()).unwrap_or(c);
    base.to_lowercase().next()
}

/// Letra a letra, para não deixar cópias do texto na memória.
fn contem(texto: impl Iterator<Item = char> + Clone, busca: &[char]) -> bool {
    let mut t = texto.filter_map(dobrar);
    loop {
        let mut daqui = t.clone();
        if busca.iter().all(|b| daqui.next() == Some(*b)) {
            return true;
        }
        if t.next().is_none() {
            return false;
        }
    }
}

/// "agora", "há 5 min", "há 2 h".
pub fn ha(passou: Duration) -> String {
    match passou.as_secs() / 60 {
        0 => t("agora").into(),
        m @ 1..60 => tf("há {} min", &[&m]),
        m @ 60..1440 => tf("há {} h", &[&(m / 60)]),
        m if m < 2880 => t("há 1 dia").into(),
        m => tf("há {} dias", &[&(m / 1440)]),
    }
}

/// O histórico e o que a janela mostra dele.
#[derive(Default)]
pub struct Modelo {
    /// Do mais recente para o mais antigo.
    pub itens: Vec<Item>,
    /// Posições de `itens` que passaram pela busca.
    pub lista: Vec<usize>,
    pub busca: Edicao,
    pub escolhido: Option<u64>,
    ultimo: u64,
}

impl Modelo {
    /// `false` se não coube e nada mudou.
    pub fn guardar(&mut self, novo: Novo, agora: Instant) -> bool {
        self.expirar(agora);
        if let Some(i) = self.itens.iter().position(|i| i.novo.tipo == novo.tipo && *i.novo.dados == *novo.dados) {
            let mut item = self.itens.remove(i);
            item.quando = agora;
            self.itens.insert(0, item);
            self.refiltrar();
            return true;
        }
        let soma = |v: &[Item], so_fixados: bool| v.iter().filter(|i| i.fixado || !so_fixados).fold((0, 0), |s, i| (s.0 + 1, s.1 + i.novo.bytes()));
        let cabe = |(n, b): (usize, usize)| n < MAX_ITENS && b + novo.bytes() <= MAX_TOTAL;
        // Se nem tirando todos os outros caberia, os outros ficam.
        if novo.dados.is_empty() || novo.dados.len() > MAX_ITEM || !cabe(soma(&self.itens, true)) {
            return false;
        }
        while !cabe(soma(&self.itens, false)) {
            let Some(i) = self.itens.iter().rposition(|i| !i.fixado) else { return false };
            self.itens.remove(i);
        }
        self.ultimo += 1;
        self.itens.insert(0, Item { id: self.ultimo, novo, quando: agora, fixado: false });
        self.refiltrar();
        true
    }
    /// Os que já passaram da hora vão embora.
    pub fn expirar(&mut self, agora: Instant) -> bool {
        self.so_ficam(|i| i.fixado || agora.saturating_duration_since(i.quando) < VALIDADE)
    }
    /// Quanto falta para o próximo ir embora.
    pub fn proximo_fim(&self, agora: Instant) -> Option<Duration> {
        self.itens.iter().filter(|i| !i.fixado).map(|i| VALIDADE.saturating_sub(agora.saturating_duration_since(i.quando))).min()
    }
    fn so_ficam(&mut self, fica: impl Fn(&Item) -> bool) -> bool {
        let (antes, lugar) = (self.itens.len(), self.posicao());
        self.itens.retain(fica);
        if self.itens.len() == antes {
            return false;
        }
        self.refiltrar();
        // A escolha passa para quem subiu para o lugar do que saiu.
        if let (Some(p), None) = (lugar, self.posicao()) {
            self.escolher(p.min(self.lista.len().saturating_sub(1)));
        }
        true
    }
    pub fn apagar(&mut self, id: u64) -> bool {
        self.so_ficam(|i| i.id != id)
    }
    pub fn limpar(&mut self) -> bool {
        self.so_ficam(|i| i.fixado)
    }
    pub fn apagar_tudo(&mut self) -> bool {
        self.so_ficam(|_| false)
    }
    pub fn alternar_fixado(&mut self, id: u64) -> bool {
        let Some(i) = self.itens.iter_mut().find(|i| i.id == id) else { return false };
        i.fixado = !i.fixado;
        true
    }
    pub fn item(&self, id: u64) -> Option<&Item> {
        self.itens.iter().find(|i| i.id == id)
    }
    pub fn visiveis(&self) -> impl Iterator<Item = &Item> {
        self.lista.iter().map(|&i| &self.itens[i])
    }
    pub fn posicao(&self) -> Option<usize> {
        self.visiveis().position(|i| Some(i.id) == self.escolhido)
    }
    pub fn escolher(&mut self, posicao: usize) {
        self.escolhido = self.lista.get(posicao).map(|&i| self.itens[i].id);
    }
    pub fn mover(&mut self, passo: isize) {
        let p = self.posicao().map_or(0, |p| p.saturating_add_signed(passo));
        self.escolher(p.min(self.lista.len().saturating_sub(1)));
    }
    fn refiltrar(&mut self) {
        let busca: Vec<char> = self.busca.texto.trim().chars().filter_map(dobrar).collect();
        self.lista = (0..self.itens.len()).filter(|&i| busca.is_empty() || self.itens[i].combina(&busca)).collect();
    }
    fn buscar(&mut self) {
        self.refiltrar();
        self.escolher(0);
    }
    /// Mexe na busca por `f` e, se o texto mudou, procura de novo. Falso se nem o cursor saiu do lugar.
    pub fn editar(&mut self, f: impl FnOnce(&mut Edicao) -> bool) -> bool {
        let antes = self.busca.clone();
        let mudou = self.busca.numa_busca(f);
        if self.busca.texto != antes.texto {
            self.buscar();
        }
        mudou
    }
    pub fn limpar_busca(&mut self) {
        self.busca = Edicao::default();
        self.buscar();
    }
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use crate::segredo::ZERADOS;

    pub fn texto(s: &str) -> Novo {
        Novo { tipo: Tipo::Texto, dados: Segredo::novo(s.encode_utf16().flat_map(u16::to_le_bytes).collect()), miniatura: None, medida: (0, 0) }
    }
    fn peso(n: usize, marca: u8) -> Novo {
        Novo { tipo: Tipo::Png, dados: Segredo::novo(vec![marca; n]), miniatura: None, medida: (1, 1) }
    }
    #[test]
    fn resumo_de_arquivos() {
        let resumo = |v: &[&str]| {
            let novo = Novo { tipo: Tipo::Arquivos, dados: Segredo::novo(lista_de_arquivos(v)), miniatura: None, medida: (0, 0) };
            let mut m = Modelo::default();
            assert!(m.guardar(novo, Instant::now()));
            m.itens[0].resumo()
        };
        assert_eq!(resumo(&[r"C:\a\b.txt"]), "b.txt\nC:\\a");
        // Terminar em barra já derrubou a Doca quando o nome tinha acento.
        assert_eq!(resumo(&["C:\\é\\"]), "é\nC:");
        assert_eq!(resumo(&["C:\\"]), "C:\n");
        resumo(&["\\\\"]);
        assert!(resumo(&[&"é".repeat(9000)]).chars().count() < 300);
        assert!(resumo(&["é".repeat(9000).as_str(); 20]).chars().count() < 2200);
    }
    pub fn lista_de_arquivos(v: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; 20];
        (b[0], b[16]) = (20, 1);
        for c in v {
            b.extend(c.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        b.extend([0, 0]);
        b
    }
    fn vistos(m: &Modelo) -> Vec<String> {
        m.visiveis().map(|i| i.resumo()).collect()
    }

    #[test]
    fn repetir_sobe_sem_duplicar() {
        let (mut m, t) = (Modelo::default(), Instant::now());
        for s in ["um", "dois", "um"] {
            assert!(m.guardar(texto(s), t));
        }
        assert_eq!(vistos(&m), ["um", "dois"]);
        // O fixado continua fixado ao subir.
        let id = m.itens[1].id;
        m.alternar_fixado(id);
        m.guardar(texto("dois"), t);
        assert!(m.itens[0].fixado && m.itens.len() == 2);
    }

    #[test]
    fn limites_de_quantidade_e_tamanho() {
        let (mut m, t) = (Modelo::default(), Instant::now());
        m.guardar(texto("fixo"), t);
        m.alternar_fixado(1);
        for i in 0..100 {
            m.guardar(texto(&format!("t{i}")), t);
        }
        assert_eq!(m.itens.len(), MAX_ITENS);
        assert!(m.itens[0].id == 101 && m.itens[MAX_ITENS - 1].fixado);

        let mut m = Modelo::default();
        assert!(!m.guardar(peso(MAX_ITEM + 1, 0), t));
        for i in 0..6 {
            assert!(m.guardar(peso(MAX_ITEM, i), t));
        }
        assert_eq!(m.itens.len(), 4);
        // Tudo fixado e cheio: o novo fica de fora e nada se perde.
        (m.itens[0].fixado, m.itens[1].fixado, m.itens[2].fixado, m.itens[3].fixado) = (true, true, true, true);
        assert!(!m.guardar(texto("não cabe"), t));
        assert_eq!(m.itens.len(), 4);
    }

    #[test]
    fn somem_depois_de_oito_horas_menos_os_fixados() {
        let (mut m, t) = (Modelo::default(), Instant::now());
        m.guardar(texto("velho"), t);
        m.guardar(texto("fixo"), t);
        m.alternar_fixado(2);
        m.guardar(texto("novo"), t + Duration::from_secs(60));
        assert_eq!(m.proximo_fim(t + Duration::from_secs(60)), Some(VALIDADE - Duration::from_secs(60)));
        assert!(!m.expirar(t + VALIDADE - Duration::from_secs(1)));
        assert!(m.expirar(t + VALIDADE));
        assert_eq!(vistos(&m), ["novo", "fixo"]);
        assert!(m.expirar(t + VALIDADE * 20));
        assert_eq!(vistos(&m), ["fixo"]);
        assert_eq!(m.proximo_fim(t), None);
    }

    #[test]
    fn apagar_zera_cada_byte() {
        let (mut m, t) = (Modelo::default(), Instant::now());
        m.guardar(peso(1000, 1), t);
        m.guardar(peso(500, 2), t);
        m.alternar_fixado(1);
        let antes = ZERADOS.get();
        assert!(m.limpar());
        assert_eq!((ZERADOS.get() - antes, m.itens.len()), (500, 1));
        assert!(m.apagar_tudo());
        assert_eq!((ZERADOS.get() - antes, m.itens.len()), (1500, 0));
        m.guardar(peso(300, 3), t);
        drop(m);
        assert_eq!(ZERADOS.get() - antes, 1800);
    }

    #[test]
    fn busca_sem_acento_e_escolha() {
        let (mut m, t) = (Modelo::default(), Instant::now());
        m.guardar(texto("Reunião às 15h"), t);
        m.guardar(Novo { tipo: Tipo::Arquivos, dados: Segredo::novo(lista_de_arquivos(&[r"C:\Reuniões\foto.png", r"C:\x\Relatório.docx"])), miniatura: None, medida: (0, 0) }, t);
        m.guardar(texto("outra coisa"), t);
        assert!(m.editar(|e| e.inserir("reuniao", 64)));
        // A pasta não conta, só o nome do arquivo.
        assert_eq!(vistos(&m), ["Reunião às 15h"]);
        assert_eq!(m.escolhido, Some(1));
        m.limpar_busca();
        assert!(m.editar(|e| e.inserir("RELATO", 64)));
        assert_eq!(vistos(&m), ["2 arquivos\nfoto.png, Relatório.docx"]);
        assert!(m.editar(|e| e.apagar(false, true)) && m.busca.texto.is_empty() && vistos(&m).len() == 3);
        m.escolher(1);
        m.apagar(2);
        assert_eq!(m.escolhido, Some(1));
        m.apagar(1);
        assert_eq!(m.escolhido, Some(3));
        m.apagar(3);
        assert_eq!(m.escolhido, None);
        m.mover(1);
        assert_eq!(m.escolhido, None);
    }

    #[test]
    fn resumos() {
        let r = |s: &str| Item { id: 0, novo: texto(s), quando: Instant::now(), fixado: false }.resumo();
        assert_eq!(r("  a\t b \r\n\r\n   c\r\n"), "a b \nc");
        assert_eq!(r("a\nb\nc"), "a\nb…");
        assert!(r(&"x".repeat(9000)).len() < 260);
        assert_eq!(caminhos(&lista_de_arquivos(&[r"C:\a.txt"])), [r"C:\a.txt"]);
        assert!(caminhos(&[1, 2, 3]).is_empty() && caminhos(&[255; 24]).is_empty() && caminhos(&[0; 40]).is_empty());
        let m = |n| ha(Duration::from_secs(n));
        assert_eq!([m(59), m(300), m(7300), m(90000), m(200000)], [t("agora"), "há 5 min", "há 2 h", t("há 1 dia"), "há 2 dias"]);
    }
}
