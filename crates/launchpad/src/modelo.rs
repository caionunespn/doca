//! O que está na tela: itens, busca, página e seleção. Não desenha nada.
use crate::grade::Grade;
use doca_tipos::{Achado, ItemLaunchpad};
use smooth_shapes::Rect;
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
    /// Posição em `lista`. Só um dos dois, `escolhido` ou `achado`, existe de cada vez.
    pub escolhido: Option<usize>,
    /// Posição em `achados`.
    pub achado: Option<usize>,
    /// Ficam os do texto anterior até chegarem os deste, para a tela não piscar.
    pub achados: Vec<Achado>,
    /// `achados` já é a resposta do texto que está na busca.
    pub em_dia: bool,
    /// Nem aplicativo nem achado. Também espera a resposta seguinte para mudar.
    pub nada: bool,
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
        if self.escolhido.is_none() && self.achado.is_none() {
            self.escolher_primeiro();
        }
        self.nada &= self.lista.is_empty();
        self.pagina = self.pagina.min(g.paginas(self.lista.len()) - 1);
    }
    pub fn buscando(&self) -> bool {
        !self.texto().is_empty()
    }
    /// O que se procura: espaços nas pontas não mudam nada.
    pub fn texto(&self) -> &str {
        self.busca.trim()
    }
    fn escolher_primeiro(&mut self) {
        self.escolhido = (self.buscando() && !self.lista.is_empty()).then_some(0);
        self.achado = (self.escolhido.is_none() && !self.achados.is_empty()).then_some(0);
    }
    fn mudar(&mut self, busca: String) {
        self.em_dia &= busca.trim() == self.texto();
        self.busca = busca;
        self.lista = filtrar(&self.nomes, &self.busca);
        self.pagina = 0;
        if !self.buscando() {
            self.achados.clear();
        }
        self.nada &= self.buscando() && self.lista.is_empty();
        self.escolher_primeiro();
    }
    pub fn limpar(&mut self) {
        self.mudar(String::new());
    }
    /// Falso, sem mudar nada, se a busca já é outra.
    pub fn receber(&mut self, texto: &str, achados: &[Achado], g: &Grade) -> bool {
        if texto.trim() != self.texto() || !self.buscando() {
            return false;
        }
        let antes = self.achado.and_then(|a| self.achados.get(a)).map(|a| a.id.clone());
        let mut vistos = HashSet::new();
        self.achados = achados.iter().filter(|a| vistos.insert(a.id.as_str())).cloned().collect();
        // Só os que cabem mesmo com os apps ocupando tudo o que podem: as setas não vão a um que não se vê.
        let cabem = g.com_achados(true).cartoes(self.tipos(), usize::MAX).len();
        self.achados.truncate(cabem);
        self.em_dia = true;
        self.nada = self.lista.is_empty() && self.achados.is_empty();
        self.achado = antes.and_then(|id| self.achados.iter().position(|a| a.id == id));
        if self.escolhido.is_none() && self.achado.is_none() {
            self.escolher_primeiro();
        }
        let g = g.com_achados(!self.achados.is_empty());
        self.pagina = self.escolhido.map_or(self.pagina, |e| e / g.por_pagina()).min(g.paginas(self.lista.len()) - 1);
        true
    }
    fn tipos(&self) -> impl Iterator<Item = doca_tipos::TipoAchado> + '_ {
        self.achados.iter().map(|a| a.tipo)
    }
    /// Onde fica cada um de `achados`.
    pub fn cartoes(&self, g: &Grade) -> Vec<Rect> {
        g.cartoes(self.tipos(), self.lista.len())
    }
    pub fn digitar(&mut self, c: char) -> bool {
        // Um espaço sozinho não procura nada, e 64 letras já não cabem em nome nenhum.
        if c.is_control() || (c == ' ' && self.busca.is_empty()) || self.busca.chars().count() >= 64 {
            return false;
        }
        self.mudar(format!("{}{c}", self.busca));
        true
    }
    pub fn apagar(&mut self, palavra: bool) -> bool {
        if self.busca.is_empty() {
            return false;
        }
        let mut busca = self.busca.clone();
        if palavra {
            busca.truncate(busca.trim_end().rfind(' ').map_or(0, |i| i + 1));
        } else {
            busca.pop();
        }
        self.mudar(busca);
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
        if let Some(a) = self.achado {
            return self.mover_achado(a, s, g);
        }
        let Some(ultimo) = self.lista.len().checked_sub(1) else { return };
        let (n, c) = (g.por_pagina(), g.colunas);
        let antes = self.escolhido;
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
        if s == Seta::Baixo && antes == Some(novo) && !self.achados.is_empty() {
            let v = self.cartoes(g);
            let x = g.caixa(novo % n).x;
            self.achado = mais_perto((0..v.len()).filter(|&i| v[i].y == v[0].y), x, |i| v[i]);
            self.escolhido = None;
            return;
        }
        self.escolhido = Some(novo);
        self.pagina = novo / n;
    }
    fn mover_achado(&mut self, a: usize, s: Seta, g: &Grade) {
        let v = self.cartoes(g);
        let Some(aqui) = v.get(a).copied() else { return };
        let na_linha = |y: Option<f32>| mais_perto((0..v.len()).filter(|&i| Some(v[i].y) == y), aqui.x, |i| v[i]);
        let alturas = v.iter().map(|r| r.y);
        let novo = match s {
            Seta::Esquerda => a.checked_sub(1),
            Seta::Direita => Some(a + 1).filter(|&i| i < v.len()),
            Seta::Baixo => na_linha(alturas.filter(|&y| y > aqui.y).min_by(f32::total_cmp)),
            Seta::Cima => na_linha(alturas.filter(|&y| y < aqui.y).max_by(f32::total_cmp)),
        };
        if novo.is_some() {
            self.achado = novo;
        } else if s == Seta::Cima && !self.lista.is_empty() {
            // Volta à última linha de apps da página.
            let n = g.por_pagina();
            let fim = ((self.pagina + 1) * n).min(self.lista.len());
            let comeco = fim - 1 - (fim - 1) % n % g.colunas;
            self.escolhido = mais_perto(comeco..fim, aqui.x, |i| g.caixa(i % n));
            self.achado = None;
        }
    }
}

fn mais_perto(quais: impl Iterator<Item = usize>, x: f32, onde: impl Fn(usize) -> Rect) -> Option<usize> {
    quais.min_by(|&a, &b| (onde(a).x - x).abs().total_cmp(&(onde(b).x - x).abs()))
}

#[cfg(test)]
mod testes {
    use super::*;
    use doca_tipos::{App, TipoAchado};

    fn achado(id: &str, tipo: TipoAchado) -> Achado {
        Achado { id: id.into(), titulo: id.into(), detalhe: String::new(), tipo, icone: None }
    }
    /// Uma conta, `c` configurações e `a` arquivos.
    fn varios(c: usize, a: usize) -> Vec<Achado> {
        let muitos = |n: usize, p: &'static str, t| (0..n).map(move |i| achado(&format!("{p}{i}"), t));
        std::iter::once(achado("conta", TipoAchado::Conta)).chain(muitos(c, "c", TipoAchado::Configuracao)).chain(muitos(a, "a", TipoAchado::Arquivo)).collect()
    }

    #[test]
    fn achados_de_texto_antigo_nao_entram() {
        let (g, mut m) = (grade(), com(40));
        "som".chars().for_each(|c| assert!(m.digitar(c)));
        assert!(m.lista.is_empty() && !m.nada && !m.em_dia);
        assert!(!m.receber("so", &varios(1, 0), &g) && m.achados.is_empty() && !m.nada);
        assert!(m.receber("som", &[], &g) && m.nada && m.em_dia);
        // Continua dizendo que não há nada até a próxima resposta, e um espaço não pede outra.
        m.digitar(' ');
        assert!(m.nada && m.em_dia);
        m.digitar('x');
        assert!(m.nada && !m.em_dia);
        assert!(m.receber("som x", &varios(1, 1), &g) && !m.nada);
        assert_eq!((m.escolhido, m.achado), (None, Some(0)));
        // Os de antes ficam na tela enquanto os novos não chegam.
        m.apagar(false);
        assert!(!m.em_dia && m.achados.len() == 3);
        m.limpar();
        assert!(m.achados.is_empty() && m.achado.is_none() && !m.nada && !m.receber("", &varios(1, 0), &g));
    }

    #[test]
    fn setas_passam_dos_apps_aos_achados() {
        let (g, mut m) = (grade(), com(40));
        m.digitar('a');
        m.escolhido = Some(20);
        // Com achados cabem duas linhas: o vigésimo primeiro vai para a segunda página.
        assert!(m.receber("a", &varios(4, 6), &g));
        let g = g.com_achados(true);
        assert_eq!((m.pagina, m.escolhido, m.achado), (1, Some(20), None));
        let mut vai = |s| {
            m.mover(s, &g);
            (m.escolhido, m.achado)
        };
        assert_eq!(vai(Seta::Baixo), (Some(27), None));
        assert_eq!(vai(Seta::Baixo), (None, Some(0)));
        assert_eq!(vai(Seta::Baixo), (None, Some(1)));
        assert_eq!(vai(Seta::Direita), (None, Some(2)));
        assert_eq!(vai(Seta::Baixo), (None, Some(5)));
        assert_eq!(vai(Seta::Esquerda), (None, Some(4)));
        assert_eq!(vai(Seta::Baixo), (None, Some(7)));
        assert_eq!(vai(Seta::Baixo), (None, Some(10)));
        assert_eq!(vai(Seta::Baixo), (None, Some(10)));
        assert_eq!(vai(Seta::Direita), (None, Some(10)));
        for _ in 0..4 {
            vai(Seta::Cima);
        }
        assert_eq!(vai(Seta::Cima), (Some(21), None));
        assert_eq!(m.pagina, 1);
    }

    #[test]
    fn a_escolha_segue_o_achado() {
        let (g, mut m) = (grade(), com(3));
        "zz".chars().for_each(|c| assert!(m.digitar(c)));
        m.receber("zz", &varios(2, 2), &g);
        m.achado = Some(3);
        m.trocar_itens(&itens(&["zzz"]), &g);
        assert_eq!((m.escolhido, m.achado), (None, Some(3)));
        let mut v = varios(2, 2);
        v.remove(0);
        v.push(v[0].clone());
        m.receber("zz", &v, &g);
        assert_eq!((m.achado, m.achados.len()), (Some(2), 4));
        m.receber("zz", &[], &g);
        assert_eq!((m.escolhido, m.achado), (Some(0), None));
    }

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
