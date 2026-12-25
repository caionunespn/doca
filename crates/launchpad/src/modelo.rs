//! O que está na tela: itens, busca, página e seleção. Não desenha nada.
use crate::grade::Grade;
use doca_tipos::ItemLaunchpad;
use std::collections::HashSet;
use windows::Win32::Globalization::{NormalizationD, NormalizeString};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seta {
    Esquerda,
    Direita,
    Cima,
    Baixo,
}

#[derive(Default)]
pub struct Modelo {
    pub itens: Vec<ItemLaunchpad>,
    /// Os nomes sem acentos e em minúsculas, na ordem de `itens`.
    nomes: Vec<String>,
    /// O que a busca deixou, em posições de `itens`.
    pub lista: Vec<usize>,
    pub busca: String,
    pub pagina: usize,
    /// Posição em `lista`.
    pub escolhido: Option<usize>,
}

pub fn simples(s: &str) -> String {
    let de: Vec<u16> = s.encode_utf16().collect();
    let mut para = vec![0u16; de.len() * 4 + 8];
    let n = unsafe { NormalizeString(NormalizationD, &de, Some(&mut para)) };
    let aberto = if n > 0 { String::from_utf16_lossy(&para[..n as usize]) } else { s.to_string() };
    aberto.chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).flat_map(char::to_lowercase).collect()
}

/// 0 no começo do nome, 1 no começo de uma palavra, 2 no meio. Os dois já passaram por `simples`.
fn nota(nome: &str, busca: &str) -> Option<u8> {
    nome.match_indices(busca)
        .map(|(i, _)| match nome[..i].chars().next_back() {
            None => 0,
            Some(c) if !c.is_alphanumeric() => 1,
            _ => 2,
        })
        .min()
}

fn filtrar(nomes: &[String], busca: &str) -> Vec<usize> {
    let busca = simples(busca.trim());
    if busca.is_empty() {
        return (0..nomes.len()).collect();
    }
    let mut v: Vec<_> = nomes.iter().enumerate().filter_map(|(i, n)| Some((nota(n, &busca)?, i))).collect();
    v.sort();
    v.into_iter().map(|(_, i)| i).collect()
}

impl Modelo {
    pub fn item(&self, posicao: usize) -> Option<&ItemLaunchpad> {
        self.itens.get(*self.lista.get(posicao)?)
    }
    pub fn trocar_itens(&mut self, itens: &[ItemLaunchpad], g: &Grade) {
        let id = self.escolhido.and_then(|e| self.item(e)).map(|i| i.app.id.clone());
        let mut vistos = HashSet::new();
        self.itens = itens.iter().filter(|i| vistos.insert(i.app.id.as_str())).cloned().collect();
        self.nomes = self.itens.iter().map(|i| simples(&i.app.nome)).collect();
        self.lista = filtrar(&self.nomes, &self.busca);
        self.escolhido = id.and_then(|id| (0..self.lista.len()).find(|&p| self.item(p).is_some_and(|i| i.app.id == id)));
        if self.escolhido.is_none() && self.buscando() {
            self.escolhido = (!self.lista.is_empty()).then_some(0);
        }
        self.pagina = self.pagina.min(g.paginas(self.lista.len()) - 1);
    }
    pub fn buscando(&self) -> bool {
        !self.busca.trim().is_empty()
    }
    fn buscar(&mut self) {
        self.lista = filtrar(&self.nomes, &self.busca);
        self.pagina = 0;
        self.escolhido = (self.buscando() && !self.lista.is_empty()).then_some(0);
    }
    pub fn limpar(&mut self) {
        self.busca.clear();
        self.buscar();
    }
    pub fn digitar(&mut self, c: char) -> bool {
        // Um espaço sozinho não procura nada, e 64 letras já não cabem em nome nenhum.
        if c.is_control() || (c == ' ' && self.busca.is_empty()) || self.busca.chars().count() >= 64 {
            return false;
        }
        self.busca.push(c);
        self.buscar();
        true
    }
    pub fn apagar(&mut self, palavra: bool) -> bool {
        if self.busca.is_empty() {
            return false;
        }
        if palavra {
            let s = self.busca.trim_end();
            self.busca.truncate(s.rfind(' ').map_or(0, |i| i + 1));
        } else {
            self.busca.pop();
        }
        self.buscar();
        true
    }
    pub fn ir_para(&mut self, pagina: usize, g: &Grade) -> bool {
        let p = pagina.min(g.paginas(self.lista.len()) - 1);
        if p == self.pagina {
            return false;
        }
        // Enter nunca abre algo que não se vê: a escolha acompanha a página.
        let n = g.por_pagina();
        self.escolhido = self.escolhido.map(|e| (p * n + e % n).min(self.lista.len() - 1));
        self.pagina = p;
        true
    }
    pub fn mover(&mut self, s: Seta, g: &Grade) {
        let Some(ultimo) = self.lista.len().checked_sub(1) else { return };
        let (n, c) = (g.por_pagina(), g.colunas);
        let novo = match self.escolhido {
            None => self.pagina * n,
            Some(e) => {
                let (pagina, linha, coluna) = (e / n, e % n / c, e % n % c);
                match s {
                    Seta::Esquerda if coluna == 0 && pagina > 0 => (pagina - 1) * n + linha * c + c - 1,
                    Seta::Esquerda => e.saturating_sub(1),
                    Seta::Direita if coluna + 1 == c && pagina < ultimo / n => (pagina + 1) * n + linha * c,
                    Seta::Direita => e + 1,
                    Seta::Cima if linha > 0 => e - c,
                    // A linha de baixo pode ser mais curta.
                    Seta::Baixo if linha + 1 < g.linhas && (e + c <= ultimo || ultimo % n / c > linha) => e + c,
                    _ => e,
                }
            }
        }
        .min(ultimo);
        self.escolhido = Some(novo);
        self.pagina = novo / n;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use doca_tipos::App;

    fn itens(nomes: &[&str]) -> Vec<ItemLaunchpad> {
        nomes.iter().map(|n| ItemLaunchpad { app: App { id: n.to_string(), nome: n.to_string(), exe: None }, fixado: false, icone: None }).collect()
    }
    fn grade() -> Grade {
        Grade::nova(1536.0, 864.0)
    }
    fn modelo(nomes: &[&str]) -> Modelo {
        let mut m = Modelo::default();
        m.trocar_itens(&itens(nomes), &grade());
        m
    }
    fn com(n: usize) -> Modelo {
        let v: Vec<String> = (0..n).map(|i| format!("App {i}")).collect();
        modelo(&v.iter().map(String::as_str).collect::<Vec<_>>())
    }
    fn achados(m: &mut Modelo, busca: &str) -> Vec<String> {
        m.limpar();
        busca.chars().for_each(|c| {
            m.digitar(c);
        });
        (0..m.lista.len()).map(|p| m.item(p).unwrap().app.nome.clone()).collect()
    }

    #[test]
    fn sem_acentos_nem_maiusculas() {
        assert_eq!(simples("Configurações É Ñ Ü ç"), "configuracoes e n u c");
        assert_eq!(simples(""), "");
        let mut m = modelo(&["Câmera", "Relógio"]);
        assert_eq!(achados(&mut m, "CAMERA"), ["Câmera"]);
        assert_eq!(achados(&mut m, "relóg"), ["Relógio"]);
        assert_eq!(achados(&mut m, "Rélo"), ["Relógio"]);
    }

    #[test]
    fn comeco_do_nome_depois_da_palavra_depois_meio() {
        let mut m = modelo(&["Barcode", "Visual Code", "Codecs", "Code", "Bloco (code)"]);
        assert_eq!(achados(&mut m, "code"), ["Codecs", "Code", "Visual Code", "Bloco (code)", "Barcode"]);
        assert_eq!(m.escolhido, Some(0));
        assert_eq!(achados(&mut m, "visual c"), ["Visual Code"]);
        assert!(achados(&mut m, "xyz").is_empty());
        assert_eq!(m.escolhido, None);
        // O meio aparece antes, mas a palavra adiante vale mais.
        assert_eq!(nota("barco arco", "arco"), Some(1));
    }

    #[test]
    fn apagar_letra_e_palavra() {
        let mut m = com(40);
        "app 1é".chars().for_each(|c| assert!(m.digitar(c)));
        assert!(m.lista.is_empty());
        assert!(m.apagar(false) && m.busca == "app 1");
        assert!(m.apagar(true) && m.busca == "app ");
        assert!(m.apagar(true) && m.busca.is_empty() && m.lista.len() == 40 && m.escolhido.is_none());
        assert!(!m.apagar(false) && !m.digitar(' ') && !m.digitar('\r'));
    }

    #[test]
    fn setas_andam_e_viram_a_pagina() {
        let (g, mut m) = (grade(), com(80));
        let mut vai = |de: usize, s| {
            m.escolhido = Some(de);
            m.mover(s, &g);
            (m.escolhido.unwrap(), m.pagina)
        };
        assert_eq!(vai(0, Seta::Direita), (1, 0));
        assert_eq!(vai(0, Seta::Esquerda), (0, 0));
        assert_eq!(vai(13, Seta::Direita), (42, 1));
        assert_eq!(vai(42, Seta::Esquerda), (13, 0));
        assert_eq!(vai(34, Seta::Direita), (63, 1));
        assert_eq!(vai(69, Seta::Direita), (79, 2));
        assert_eq!(vai(8, Seta::Cima), (1, 0));
        assert_eq!(vai(1, Seta::Cima), (1, 0));
        assert_eq!(vai(30, Seta::Baixo), (30, 0));
        // Última página: 70 a 79, com três na segunda linha.
        assert_eq!(vai(75, Seta::Baixo), (79, 2));
        assert_eq!(vai(78, Seta::Baixo), (78, 2));
        assert_eq!(vai(76, Seta::Direita), (77, 2));
        assert_eq!(vai(79, Seta::Direita), (79, 2));
        m.escolhido = None;
        m.ir_para(1, &g);
        m.mover(Seta::Baixo, &g);
        assert_eq!(m.escolhido, Some(35));
        com(0).mover(Seta::Baixo, &g);
    }

    #[test]
    fn paginas_param_nas_pontas_e_levam_a_escolha() {
        let (g, mut m) = (grade(), com(80));
        m.escolhido = Some(34);
        assert!(m.ir_para(99, &g));
        assert_eq!((m.pagina, m.escolhido), (2, Some(79)));
        assert!(!m.ir_para(3, &g));
        assert!(!com(0).ir_para(1, &g));
    }

    #[test]
    fn itens_novos_nao_perdem_busca_pagina_nem_escolha() {
        let (g, mut m) = (grade(), com(80));
        m.ir_para(2, &g);
        m.escolhido = Some(72);
        let mut v = m.itens.clone();
        v.insert(0, itens(&["Aaa"]).remove(0));
        v.push(v[3].clone());
        m.trocar_itens(&v, &g);
        assert_eq!((m.pagina, m.itens.len(), m.item(m.escolhido.unwrap()).unwrap().app.nome.as_str()), (2, 81, "App 72"));
        m.trocar_itens(&v[..10], &g);
        assert_eq!((m.pagina, m.escolhido), (0, None));
        m.digitar('a');
        m.trocar_itens(&v, &g);
        assert_eq!((m.busca.as_str(), m.escolhido), ("a", Some(0)));
    }
}
