//! O que está na tela: itens, busca, página e seleção. Não desenha nada.
use crate::grade::Grade;
use crate::pastas::{intercalar, Entrada, Pastas};
use doca_tipos::{Achado, Edicao, ItemLaunchpad};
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

/// A pasta que está aberta.
pub struct Aberta {
    pub id: String,
    pub pagina: usize,
    /// Posição entre os apps instalados dela.
    pub escolhido: Option<usize>,
    /// O nome da pasta enquanto se escreve.
    pub edicao: Option<Edicao>,
}

/// O que ocupa um lugar da grade.
pub struct Coisa<'a> {
    pub id: &'a str,
    pub nome: &'a str,
    pub pasta: bool,
    /// O próprio app, ou os primeiros da pasta.
    pub apps: Vec<&'a ItemLaunchpad>,
}

impl<'a> Coisa<'a> {
    pub fn app(i: &'a ItemLaunchpad) -> Coisa<'a> {
        Coisa { id: &i.app.id, nome: &i.app.nome, pasta: false, apps: vec![i] }
    }
}

#[derive(Default)]
pub struct Modelo {
    pub itens: Vec<ItemLaunchpad>,
    /// Os nomes sem acentos e em minúsculas, na ordem de `itens`.
    nomes: Vec<String>,
    /// O que a busca deixou; sem busca, as pastas e os apps soltos.
    pub lista: Vec<Entrada>,
    pub pastas: Pastas,
    /// Nunca durante a busca.
    pub aberta: Option<Aberta>,
    pub busca: Edicao,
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
    aberto.chars().filter(|c| !matches!(c, '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}')).flat_map(char::to_lowercase).collect()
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

/// Se `busca` é o começo de `palavra` com uma letra trocada, a mais, a menos ou fora do lugar. A primeira tem de estar certa.
fn quase(palavra: &str, busca: &str) -> bool {
    let (p, b): (Vec<char>, Vec<char>) = (palavra.chars().collect(), busca.chars().collect());
    let i = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let resto = |p_em: usize, b_em: usize| p.get(p_em..).zip(b.get(b_em..)).is_some_and(|(p, b)| p.starts_with(b));
    let trocadas = p.get(i).is_some() && p.get(i) == b.get(i + 1) && p.get(i + 1) == b.get(i);
    b.len() >= 4 && i > 0 && (resto(i + 1, i + 1) || resto(i, i + 1) || resto(i + 1, i) || (trocadas && resto(i + 2, i + 2)))
}

/// Entre dois na mesma posição, primeiro o que também tem os acentos: "ガメラ" não é "カメラ".
fn filtrar(nomes: &[String], itens: &[ItemLaunchpad], busca: &str) -> Vec<usize> {
    let exata = busca.trim().to_lowercase();
    let busca = simples(&exata);
    if busca.is_empty() {
        return (0..nomes.len()).collect();
    }
    let palavras: Vec<&str> = busca.split_whitespace().collect();
    // Fora de ordem, a pior das palavras é a que conta, e vem depois de quem tem o texto inteiro.
    let soltas = |n: &str| palavras.iter().map(|p| nota(n, p)).collect::<Option<Vec<_>>>()?.into_iter().max().map(|x| x + 3);
    let mut v: Vec<_> = nomes.iter().enumerate().filter_map(|(i, n)| Some((nota(n, &busca).or_else(|| soltas(n))?, !itens[i].app.nome.to_lowercase().contains(&exata), i))).collect();
    if v.is_empty() {
        let errada = |n: &str, p: &str| nota(n, p).is_some() || n.split(|c: char| !c.is_alphanumeric()).any(|x| quase(x, p));
        v = nomes.iter().enumerate().filter(|(_, n)| palavras.iter().all(|p| errada(n, p))).map(|(i, _)| (0, false, i)).collect();
    }
    v.sort();
    v.into_iter().map(|(_, _, i)| i).collect()
}

impl Modelo {
    /// `None` se ali há uma pasta.
    #[cfg(test)]
    pub fn item(&self, posicao: usize) -> Option<&ItemLaunchpad> {
        match *self.lista.get(posicao)? {
            Entrada::App(i) => self.itens.get(i),
            Entrada::Pasta(_) => None,
        }
    }
    pub fn id(&self, posicao: usize) -> Option<&str> {
        Some(match *self.lista.get(posicao)? {
            Entrada::App(i) => &self.itens.get(i)?.app.id,
            Entrada::Pasta(p) => &self.pastas.lista.get(p)?.id,
        })
    }
    pub fn posicao(&self, id: &str) -> Option<usize> {
        (0..self.lista.len()).find(|&p| self.id(p) == Some(id))
    }
    pub fn coisa(&self, posicao: usize) -> Option<Coisa<'_>> {
        Some(match *self.lista.get(posicao)? {
            Entrada::App(i) => Coisa::app(self.itens.get(i)?),
            Entrada::Pasta(p) => {
                let p = self.pastas.lista.get(p)?;
                Coisa { id: &p.id, nome: &p.dados.nome, pasta: true, apps: self.instalados(&p.id).take(9).collect() }
            }
        })
    }
    /// Os apps de uma pasta que existem agora, na ordem dela.
    pub fn instalados<'a>(&'a self, pasta: &str) -> impl Iterator<Item = &'a ItemLaunchpad> + 'a {
        let apps = self.pastas.uma(pasta).map_or(&[][..], |p| &p.dados.apps);
        apps.iter().filter_map(|id| self.itens.iter().find(|i| i.app.id == *id))
    }
    fn listar(&self) -> Vec<Entrada> {
        if self.buscando() {
            return filtrar(&self.nomes, &self.itens, &self.busca.texto).into_iter().map(Entrada::App).collect();
        }
        let soltos: Vec<_> = self.itens.iter().enumerate().filter(|(_, i)| !self.pastas.tem(&i.app.id)).map(|(i, _)| (i, self.nomes[i].as_str())).collect();
        let pastas = self.pastas.lista.iter().enumerate().filter(|(_, p)| self.instalados(&p.id).next().is_some());
        intercalar(&soltos, pastas.map(|(i, p)| (i, simples(&p.dados.nome))).collect())
    }
    fn id_escolhido(&self) -> Option<String> {
        self.escolhido.and_then(|e| self.id(e)).map(Into::into)
    }
    /// Refaz a lista depois de mudar itens ou pastas. A escolha segue `id`.
    fn relistar(&mut self, id: Option<String>, g: &Grade) {
        self.lista = self.listar();
        self.escolhido = id.and_then(|id| self.posicao(&id));
        self.pagina = self.pagina.min(g.paginas(self.lista.len()) - 1);
        let Some(mut a) = self.aberta.take() else { return };
        let n = self.instalados(&a.id).count();
        if n > 0 {
            a.pagina = a.pagina.min(g.pasta(n).1.paginas(n) - 1);
            a.escolhido = a.escolhido.map(|e| e.min(n - 1));
            self.aberta = Some(a);
        }
    }
    /// Mexe nas pastas por `f` e, se mudou, arruma o resto.
    pub fn mudar_pastas(&mut self, g: &Grade, f: impl FnOnce(&mut Pastas) -> bool) -> bool {
        let id = self.id_escolhido();
        let mudou = f(&mut self.pastas);
        if mudou {
            self.relistar(id, g);
        }
        mudou
    }
    pub fn abrir_pasta(&mut self, id: &str, escolher: bool) -> bool {
        let tem = !self.buscando() && self.instalados(id).next().is_some();
        if tem {
            self.aberta = Some(Aberta { id: id.into(), pagina: 0, escolhido: escolher.then_some(0), edicao: None });
        }
        tem
    }
    /// Leva a escolha e a página até `id`.
    pub fn mostrar(&mut self, id: &str, g: &Grade) {
        if let Some(p) = self.posicao(id) {
            (self.escolhido, self.pagina) = (Some(p), p / g.por_pagina());
        }
    }
    pub fn trocar_itens(&mut self, itens: &[ItemLaunchpad], g: &Grade) {
        let id = self.id_escolhido();
        let mut vistos = HashSet::new();
        self.itens = itens.iter().filter(|i| vistos.insert(i.app.id.as_str())).cloned().collect();
        self.nomes = self.itens.iter().map(|i| simples(&i.app.nome)).collect();
        self.relistar(id, g);
        if self.escolhido.is_none() && self.achado.is_none() {
            self.escolher_primeiro();
        }
        self.nada &= self.lista.is_empty();
    }
    pub fn buscando(&self) -> bool {
        !self.texto().is_empty()
    }
    /// O que se procura: espaços nas pontas não mudam nada.
    pub fn texto(&self) -> &str {
        self.busca.texto.trim()
    }
    fn escolher_primeiro(&mut self) {
        self.escolhido = (self.buscando() && !self.lista.is_empty()).then_some(0);
        self.achado = (self.escolhido.is_none() && !self.achados.is_empty()).then_some(0);
    }
    fn mudar(&mut self, busca: Edicao) {
        self.em_dia &= busca.texto.trim() == self.texto();
        self.busca = busca;
        self.aberta = None;
        self.lista = self.listar();
        self.pagina = 0;
        if !self.buscando() {
            self.achados.clear();
        }
        self.nada &= self.buscando() && self.lista.is_empty();
        self.escolher_primeiro();
    }
    pub fn limpar(&mut self) {
        self.mudar(Edicao::default());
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
    /// Mexe na busca por `f` e, se o texto mudou, procura de novo. Falso se nem o cursor saiu do lugar.
    pub fn editar(&mut self, f: impl FnOnce(&mut Edicao) -> bool) -> bool {
        let mut b = self.busca.clone();
        let mudou = b.numa_busca(f);
        if b.texto != self.busca.texto {
            self.mudar(b);
        } else if mudou {
            self.busca = b;
        }
        mudou
    }
    /// Com uma pasta aberta, a página é a dela.
    pub fn ir_para(&mut self, pagina: usize, g: &Grade) -> bool {
        match self.aberta.take() {
            Some(mut a) => {
                let total = self.instalados(&a.id).count();
                let foi = virar(&mut a.pagina, &mut a.escolhido, pagina, total, &g.pasta(total).1);
                self.aberta = Some(a);
                foi
            }
            None => virar(&mut self.pagina, &mut self.escolhido, pagina, self.lista.len(), g),
        }
    }
    pub fn pagina_atual(&self) -> usize {
        self.aberta.as_ref().map_or(self.pagina, |a| a.pagina)
    }
    pub fn mover(&mut self, s: Seta, g: &Grade) {
        if let Some(mut a) = self.aberta.take() {
            let total = self.instalados(&a.id).count();
            let g = g.pasta(total).1;
            let novo = andar(a.escolhido, a.pagina, s, total, &g);
            (a.escolhido, a.pagina) = (Some(novo), novo / g.por_pagina());
            self.aberta = Some(a);
            return;
        }
        if let Some(a) = self.achado {
            return self.mover_achado(a, s, g);
        }
        if self.lista.is_empty() {
            return;
        }
        let n = g.por_pagina();
        let antes = self.escolhido;
        let novo = andar(antes, self.pagina, s, self.lista.len(), g);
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

/// Enter nunca abre algo que não se vê: a escolha acompanha a página.
fn virar(pagina: &mut usize, escolhido: &mut Option<usize>, nova: usize, total: usize, g: &Grade) -> bool {
    let p = nova.min(g.paginas(total) - 1);
    if p == *pagina {
        return false;
    }
    let n = g.por_pagina();
    *escolhido = escolhido.map(|e| (p * n + e % n).min(total - 1));
    *pagina = p;
    true
}

/// Para onde uma seta leva, entre `total` posições; tem de haver alguma.
fn andar(de: Option<usize>, pagina: usize, s: Seta, total: usize, g: &Grade) -> usize {
    let (n, c, ultimo) = (g.por_pagina(), g.colunas, total - 1);
    let Some(e) = de else { return (pagina * n).min(ultimo) };
    let (pagina, linha, coluna) = (e / n, e % n / c, e % n % c);
    let novo = match s {
        Seta::Esquerda if coluna == 0 && pagina > 0 => (pagina - 1) * n + linha * c + c - 1,
        Seta::Esquerda => e.saturating_sub(1),
        Seta::Direita if coluna + 1 == c && pagina < ultimo / n => (pagina + 1) * n + linha * c,
        Seta::Direita => e + 1,
        Seta::Cima if linha > 0 => e - c,
        // A linha de baixo pode ser mais curta.
        Seta::Baixo if linha + 1 < g.linhas && (e + c <= ultimo || ultimo % n / c > linha) => e + c,
        _ => e,
    };
    novo.min(ultimo)
}

fn mais_perto(quais: impl Iterator<Item = usize>, x: f32, onde: impl Fn(usize) -> Rect) -> Option<usize> {
    quais.min_by(|&a, &b| (onde(a).x - x).abs().total_cmp(&(onde(b).x - x).abs()))
}

#[cfg(test)]
mod testes {
    use super::*;
    use doca_tipos::{App, PastaLaunchpad, TipoAchado};

    impl Modelo {
        fn digitar(&mut self, c: char) -> bool {
            self.editar(|e| e.inserir(c.encode_utf8(&mut [0; 4]), 64))
        }
        fn apagar(&mut self, palavra: bool) -> bool {
            self.editar(|e| e.apagar(false, palavra))
        }
    }

    #[test]
    fn mover_o_cursor_nao_procura_de_novo() {
        let mut m = com(40);
        "app 1".chars().for_each(|c| assert!(m.digitar(c)));
        m.escolhido = Some(3);
        assert!(m.editar(Edicao::selecionar_tudo) && m.escolhido == Some(3) && m.busca.selecionado() == "app 1");
        assert!(m.digitar(' ') && m.busca.texto.is_empty() && !m.buscando());
        assert!(m.editar(Edicao::desfazer) && m.busca.texto == "app 1" && m.escolhido == Some(0));
    }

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
    fn pastas_na_grade_e_soltas_na_busca() {
        let (g, mut m) = (grade(), modelo(&["App", "Foto", "Mapa", "Nota"]));
        let ids = |m: &Modelo| (0..m.lista.len()).map(|p| m.coisa(p).unwrap().nome.to_string()).collect::<Vec<_>>();
        m.escolhido = Some(3);
        let conjunto =
            [PastaLaunchpad { nome: "Fé".into(), apps: ["Nota", "sumido", "App"].map(Into::into).into() }, PastaLaunchpad { nome: "Só sumidos".into(), apps: ["x", "y"].map(Into::into).into() }];
        assert!(m.mudar_pastas(&g, |p| p.trocar(&conjunto)));
        assert_eq!(ids(&m), ["Fé", "Foto", "Mapa"]);
        assert_eq!((m.escolhido, m.pastas.conjunto()), (None, conjunto.to_vec()));
        assert_eq!(m.coisa(0).unwrap().apps.iter().map(|i| i.app.nome.as_str()).collect::<Vec<_>>(), ["Nota", "App"]);
        let id = m.id(0).unwrap().to_string();
        assert!(m.abrir_pasta(&id, true) && m.aberta.is_some());
        m.mover(Seta::Direita, &g);
        m.mover(Seta::Direita, &g);
        assert_eq!((m.aberta.as_ref().unwrap().escolhido, m.escolhido), (Some(1), None));
        // Escrever fecha a pasta e acha o app que está nela.
        m.digitar('n');
        assert!(m.aberta.is_none() && !m.abrir_pasta(&id, false));
        assert_eq!(ids(&m), ["Nota"]);
        m.limpar();
        // O app sumido volta e continua na pasta; sem nenhum instalado ela não aparece.
        m.trocar_itens(&itens(&["App", "Foto", "sumido"]), &g);
        assert_eq!((ids(&m), m.coisa(0).unwrap().apps.len()), (vec!["Fé".into(), "Foto".to_string()], 2));
        m.abrir_pasta(&id, false);
        m.trocar_itens(&itens(&["Foto"]), &g);
        assert!(m.aberta.is_none() && ids(&m) == ["Foto"] && m.pastas.conjunto() == conjunto);
    }

    #[test]
    fn paginas_e_setas_dentro_da_pasta() {
        let (g, mut m) = (grade(), com(40));
        let apps = (0..32).map(|i| format!("App {i}")).collect();
        m.mudar_pastas(&g, |p| p.trocar(&[PastaLaunchpad { nome: "Muitos".into(), apps }]));
        let id = m.id(8).unwrap().to_string();
        assert!(m.abrir_pasta(&id, false));
        assert!(m.ir_para(1, &g) && m.pagina_atual() == 1 && m.pagina == 0);
        m.mover(Seta::Baixo, &g);
        assert_eq!(m.aberta.as_ref().unwrap().escolhido, Some(15));
        m.mover(Seta::Esquerda, &g);
        assert_eq!(m.pagina_atual(), 0);
        assert!(m.ir_para(9, &g) && m.pagina_atual() == 2);
        m.mudar_pastas(&g, |p| (0..20).all(|i| p.tirar(&format!("App {i}"))));
        assert_eq!(m.pagina_atual(), 0);
    }

    #[test]
    fn sem_acentos_nem_maiusculas() {
        assert_eq!(simples("Configurações É Ñ Ü ç"), "configuracoes e n u c");
        assert_eq!(simples(""), "");
        let mut m = modelo(&["Câmera", "Relógio"]);
        assert_eq!(achados(&mut m, "CAMERA"), ["Câmera"]);
        assert_eq!(achados(&mut m, "relóg"), ["Relógio"]);
        assert_eq!(achados(&mut m, "Rélo"), ["Relógio"]);
        let mut m = modelo(&["カメラ", "ガメラ"]);
        assert_eq!(achados(&mut m, "ガメラ"), ["ガメラ", "カメラ"]);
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
    fn palavras_fora_de_ordem_e_uma_letra_errada() {
        let mut m = modelo(&["Calculadora", "Studio Code", "Visual Studio Code", "Spotify"]);
        assert_eq!(achados(&mut m, "studio code"), ["Studio Code", "Visual Studio Code"]);
        assert_eq!(achados(&mut m, "code vis"), ["Visual Studio Code"]);
        for certo_de in ["spitify", "sptify", "spootify", "psotify", "sopti", "spotifyy"] {
            assert_eq!(achados(&mut m, certo_de).len(), usize::from(certo_de != "psotify"), "{certo_de}");
        }
        assert_eq!(achados(&mut m, "vusual code"), ["Visual Studio Code"]);
        assert!(achados(&mut m, "spx").is_empty(), "curta demais para adivinhar");
        assert!(achados(&mut m, "spatula").is_empty());
    }

    #[test]
    fn apagar_letra_e_palavra() {
        let mut m = com(40);
        "app 1é".chars().for_each(|c| assert!(m.digitar(c)));
        assert!(m.lista.is_empty());
        assert!(m.apagar(false) && m.busca.texto == "app 1");
        assert!(m.apagar(true) && m.busca.texto == "app ");
        assert!(m.apagar(true) && m.busca.texto.is_empty() && m.lista.len() == 40 && m.escolhido.is_none());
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
        assert_eq!((m.busca.texto.as_str(), m.escolhido), ("a", Some(0)));
    }
}
