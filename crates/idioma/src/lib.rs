//! Os textos da Doca em cada língua. No código eles ficam em português, e o português é a chave de cada um em
//! `textos/*.txt`. O que falta numa língua sai em inglês.
use doca_tipos::Idioma;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;
use windows::Win32::Globalization::{GetUserDefaultLocaleName, GetUserDefaultUILanguage};

/// Na ordem em que aparecem para escolher: a língua, o nome dela nela mesma, a etiqueta e os textos.
const LINGUAS: [(Idioma, &str, &str, &str); 8] = [
    (Idioma::Portugues, "Português", "pt-BR", ""),
    (Idioma::Ingles, "English", "en-US", include_str!("../textos/en.txt")),
    (Idioma::Espanhol, "Español", "es-ES", include_str!("../textos/es.txt")),
    (Idioma::Frances, "Français", "fr-FR", include_str!("../textos/fr.txt")),
    (Idioma::Alemao, "Deutsch", "de-DE", include_str!("../textos/de.txt")),
    (Idioma::Japones, "日本語", "ja-JP", include_str!("../textos/ja.txt")),
    (Idioma::Chines, "简体中文", "zh-CN", include_str!("../textos/zh.txt")),
    (Idioma::Coreano, "한국어", "ko-KR", include_str!("../textos/ko.txt")),
];
const PORTUGUES: usize = 0;
const INGLES: usize = 1;

/// A posição em `LINGUAS`. Até `definir`, o português do código: os testes não dependem do Windows de quem os roda.
static ATUAL: AtomicU8 = AtomicU8::new(PORTUGUES as u8);

/// O que se pode escolher, com o nome a mostrar. Seguir o Windows vem primeiro.
pub fn todos() -> Vec<(Idioma, &'static str)> {
    std::iter::once((Idioma::Windows, t("Do Windows"))).chain(LINGUAS.iter().map(|l| (l.0, l.1))).collect()
}

/// Vale para tudo que for pintado daqui em diante.
pub fn definir(i: Idioma) {
    let n = LINGUAS.iter().position(|l| l.0 == i).unwrap_or_else(do_windows);
    ATUAL.store(n as u8, Ordering::Relaxed);
}

/// Só para os exemplos: a de `DOCA_LINGUA`, como `de-DE`.
#[doc(hidden)]
pub fn do_exemplo() -> &'static str {
    let quer = std::env::var("DOCA_LINGUA").unwrap_or_default();
    definir(LINGUAS.iter().find(|l| l.2 == quer).map_or(Idioma::Portugues, |l| l.0));
    etiqueta()
}

/// A etiqueta da língua, como `ja-JP`, para datas e para escolher a forma certa dos ideogramas.
pub fn etiqueta() -> &'static str {
    LINGUAS[atual()].2
}

/// Para escrever datas: a região da pessoa, com os formatos que ela escolheu, se for da mesma língua da Doca.
pub fn regiao() -> String {
    let mut b = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut b) }.max(1) as usize - 1;
    let dela = String::from_utf16_lossy(&b[..n]);
    if dela.get(..2) == etiqueta().get(..2) {
        dela
    } else {
        etiqueta().into()
    }
}

/// Se os decimais levam vírgula.
pub fn virgula() -> bool {
    !["en", "ja", "zh", "ko"].contains(&&etiqueta()[..2])
}

/// O texto na língua escolhida.
pub fn t(portugues: &'static str) -> &'static str {
    em(atual(), portugues)
}

/// Como `t`, com cada `{}` trocado por um dos valores, na ordem. Numa tradução, `{2}` é o segundo valor, para quando
/// a língua pede outra ordem.
pub fn tf(portugues: &'static str, valores: &[&dyn Display]) -> String {
    preenche(t(portugues), valores)
}

fn preenche(texto: &str, valores: &[&dyn Display]) -> String {
    let mut partes = texto.split('{');
    let mut s = String::from(partes.next().unwrap_or_default());
    for (i, p) in partes.enumerate() {
        let (qual, resto) = p.split_once('}').unwrap_or(("", p));
        let i = qual.parse().map_or(i, |n: usize| n - 1);
        s += &valores.get(i).map(|v| v.to_string()).unwrap_or_default();
        s += resto;
    }
    s
}

fn atual() -> usize {
    ATUAL.load(Ordering::Relaxed).into()
}

fn do_windows() -> usize {
    da_lingua(unsafe { GetUserDefaultUILanguage() })
}

/// Pelo número que o Windows dá à língua, sem olhar o país.
fn da_lingua(id: u16) -> usize {
    let i = match id & 0x3ff {
        0x16 => return PORTUGUES,
        0x0a => Idioma::Espanhol,
        0x0c => Idioma::Frances,
        0x07 => Idioma::Alemao,
        0x11 => Idioma::Japones,
        0x04 => Idioma::Chines,
        0x12 => Idioma::Coreano,
        _ => return INGLES,
    };
    LINGUAS.iter().position(|l| l.0 == i).unwrap_or(INGLES)
}

fn em(lingua: usize, portugues: &'static str) -> &'static str {
    if lingua == PORTUGUES {
        return portugues;
    }
    let acha = |n: usize| tabela(n).get(portugues).map(String::as_str);
    acha(lingua).or_else(|| acha(INGLES)).unwrap_or(portugues)
}

fn tabela(lingua: usize) -> &'static HashMap<String, String> {
    static LIDAS: [OnceLock<HashMap<String, String>>; LINGUAS.len()] = [const { OnceLock::new() }; LINGUAS.len()];
    LIDAS[lingua].get_or_init(|| ler(LINGUAS[lingua].3))
}

/// Uma linha `> ` com o português e, na de baixo, a tradução. `\n` é uma quebra de linha.
fn ler(arquivo: &str) -> HashMap<String, String> {
    let quebra = |s: &str| s.trim_end().replace("\\n", "\n");
    let linhas: Vec<&str> = arquivo.lines().collect();
    linhas.windows(2).filter_map(|l| Some((quebra(l[0].strip_prefix("> ")?), quebra(l[1])))).filter(|(_, v)| !v.is_empty()).collect()
}

/// As línguas em que este texto falta, ou em que não tem os mesmos `{}`. Para os testes de quem guarda textos em
/// tabelas, que o teste daqui não vê.
#[doc(hidden)]
pub fn falta(portugues: &str) -> Vec<&'static str> {
    let vagas = |s: &str| s.matches('{').count();
    let certa = |n: usize| tabela(n).get(portugues).is_some_and(|v| vagas(v) == vagas(portugues));
    (INGLES..LINGUAS.len()).filter(|n| !certa(*n)).map(|n| LINGUAS[n].2).collect()
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::path::Path;

    /// O código de todas as partes, sem os testes.
    fn fontes(p: &Path, junta: &mut Vec<String>) {
        for e in std::fs::read_dir(p).unwrap().flatten().map(|e| e.path()) {
            if e.is_dir() && !e.ends_with("target") {
                fontes(&e, junta);
            } else if e.extension().is_some_and(|x| x == "rs") {
                let s = std::fs::read_to_string(&e).unwrap().replace('\r', "");
                junta.push(s.split("#[cfg(test)]\nmod testes").next().unwrap().into());
            }
        }
    }
    fn codigo() -> Vec<String> {
        let mut v = vec![];
        fontes(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."), &mut v);
        v
    }
    /// O que está entre as aspas que abrem em `s`.
    fn literal(s: &str) -> Option<String> {
        let mut texto = String::new();
        let mut letras = s.strip_prefix('"')?.chars();
        loop {
            match letras.next()? {
                '"' => return Some(texto),
                '\\' => texto.push(if let Some('n') = letras.next() { '\n' } else { '"' }),
                c => texto.push(c),
            }
        }
    }

    /// Todos os textos dele: pode ser uma escolha, como `if x { "a" } else { "b" }`.
    fn do_primeiro_argumento(s: &str) -> Vec<String> {
        let (mut v, mut nivel, mut i) = (vec![], 0, 0);
        while let Some(c) = s[i..].chars().next() {
            match c {
                '"' => {
                    let fim = s[i + 1..].match_indices('"').find(|(n, _)| !s[..i + 1 + n].ends_with('\\')).unwrap().0;
                    v.extend(literal(&s[i..]));
                    i += fim + 1;
                }
                '(' | '{' | '[' => nivel += 1,
                ')' | '}' | ']' | ',' if nivel == 0 => break,
                ')' | '}' | ']' => nivel -= 1,
                _ => {}
            }
            i += c.len_utf8();
        }
        v
    }

    #[test]
    fn todo_texto_do_codigo_tem_traducao() {
        let mut faltam = vec![];
        for s in codigo() {
            for (i, _) in s.match_indices("t(").chain(s.match_indices("tf(")) {
                if s[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.') {
                    continue;
                }
                let dentro = s[i..].split_once('(').unwrap().1.trim_start();
                for texto in do_primeiro_argumento(dentro) {
                    let em = falta(&texto);
                    if !em.is_empty() {
                        faltam.push(format!("{texto:?} em {em:?}"));
                    }
                }
            }
        }
        faltam.sort();
        faltam.dedup();
        assert!(faltam.is_empty(), "{} sem tradução:\n{}", faltam.len(), faltam.join("\n"));
    }

    #[test]
    fn nenhuma_traducao_sobra() {
        let tudo = codigo().join("\n");
        for (n, l) in LINGUAS.iter().enumerate().skip(INGLES) {
            assert_eq!(tabela(n).len(), l.3.lines().filter(|l| l.starts_with("> ")).count(), "{}: um texto repetido ou sem tradução", l.2);
            let so_nesta: Vec<_> = tabela(n).keys().filter(|k| !tabela(INGLES).contains_key(*k)).collect();
            assert!(so_nesta.is_empty(), "{}: {so_nesta:?}", l.2);
        }
        let sobram: Vec<_> = tabela(INGLES).keys().filter(|k| !tudo.contains(&format!("\"{}\"", k.replace('"', "\\\"").replace('\n', "\\n")))).collect();
        assert!(sobram.is_empty(), "{sobram:?}");
    }

    #[test]
    fn segue_o_windows_e_cai_no_ingles() {
        // Brasil, Portugal, México, Taiwan e Itália.
        assert_eq!([0x416, 0x816, 0x80a, 0x404, 0x410].map(|i| LINGUAS[da_lingua(i)].2), ["pt-BR", "pt-BR", "es-ES", "zh-CN", "en-US"]);
        assert_eq!(em(INGLES, "isto não existe"), "isto não existe");
        assert_eq!(ler("# nota\n> a\\nb\nc\\nd\n\n> vazio\n\n"), HashMap::from([("a\nb".to_string(), "c\nd".to_string())]));
        assert_eq!(preenche("{} de {}", &[&"maio", &2026]), "maio de 2026");
        assert_eq!(preenche("{2}年{1}", &[&"5月", &2026]), "2026年5月");
    }
}
