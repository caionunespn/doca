//! O que está fixado, aberto e em uso, e o que cada clique quer dizer. Sem nada de Windows aqui.
use crate::espacos;
use doca_idioma::t;
use doca_tipos::{agrupar, Aberta, App, Espaco, Imagem, ItemDock, ItemLaunchpad, Janela, JanelaInfo, Marca, PastaLaunchpad, Recente, LIXEIRA};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct Estado {
    pub fixados: Vec<App>,
    pub instalados: Vec<App>,
    pub janelas: Vec<JanelaInfo>,
    /// `None` quando já foi pedido e ainda não chegou, ou não existe.
    pub icones: HashMap<String, Option<Arc<Imagem>>>,
    /// O que os programas puseram nos botões das janelas deles.
    pub marcas: HashMap<Janela, Marca>,
    /// As do launchpad, que podem estar na dock como grupos.
    pub pastas: Vec<PastaLaunchpad>,
    pub espacos: Vec<Espaco>,
    /// O desenho de cada espaço, os ícones de que foi feito e o arranjo.
    pub miniaturas: HashMap<String, (Vec<Option<Arc<Imagem>>>, Espaco, Arc<Imagem>)>,
    /// O desenho de cada grupo e os ícones de que foi feito.
    mosaicos: HashMap<String, (Vec<Arc<Imagem>>, Arc<Imagem>)>,
    pub itens: Vec<ItemDock>,
    /// As janelas por ordem de uso, a mais recente primeiro.
    recentes: Vec<Janela>,
}

#[derive(Debug, PartialEq)]
pub enum Fazer {
    Abrir(App),
    Ativar(Janela),
    Minimizar(Janela),
    Nada,
}

impl Estado {
    pub fn janelas(&mut self, janelas: Vec<JanelaInfo>) {
        self.recentes.retain(|r| janelas.iter().any(|j| j.id == *r));
        if let Some(j) = janelas.iter().find(|j| j.ativa) {
            self.recentes.retain(|r| *r != j.id);
            self.recentes.insert(0, j.id);
        }
        self.janelas = janelas;
    }

    pub fn dock(&mut self) -> &[ItemDock] {
        self.itens = agrupar(&self.fixados, &self.instalados, &self.janelas);
        for i in &mut self.itens {
            i.icone = self.icones.get(&i.app.id).cloned().flatten();
            if let Some(p) = i.app.grupo().and_then(|n| self.pastas.iter().find(|p| p.nome == n)) {
                let partes: Vec<Arc<Imagem>> = p.apps.iter().filter_map(|a| self.icones.get(a).cloned().flatten()).take(4).collect();
                let feito = self.mosaicos.get(&p.nome).filter(|(de, _)| de.len() == partes.len() && de.iter().zip(&partes).all(|(a, b)| Arc::ptr_eq(a, b))).map(|m| m.1.clone());
                i.icone = Some(feito.unwrap_or_else(|| {
                    let m = Arc::new(mosaico(&partes));
                    self.mosaicos.insert(p.nome.clone(), (partes, m.clone()));
                    m
                }));
            }
            if let Some(e) = self.espacos.iter().find(|e| i.app.espaco() && e.app().id == i.app.id) {
                i.icone = Some(espacos::desenho(e, &self.icones, &mut self.miniaturas));
            }
            let marcas = || i.janelas.iter().filter_map(|j| self.marcas.get(j));
            let titulos = self.janelas.iter().filter(|j| i.janelas.contains(&j.id)).map(|j| j.titulo.as_str());
            i.marca = Marca { contagem: titulos.filter_map(contagem).max(), selo: marcas().find_map(|m| m.selo.clone()), progresso: marcas().find_map(|m| m.progresso) };
        }
        &self.itens
    }

    pub fn launchpad(&self) -> Vec<ItemLaunchpad> {
        self.instalados.iter().map(|a| ItemLaunchpad { app: a.clone(), fixado: self.fixado(&a.id), icone: self.icones.get(&a.id).cloned().flatten() }).collect()
    }

    /// Os apps cujo ícone ainda não foi pedido, os da dock primeiro. Passam a contar como pedidos.
    pub fn faltam_icones(&mut self) -> Vec<App> {
        let mut v = vec![];
        let dos_espacos = self.espacos.iter().flat_map(|e| &e.janelas).map(|j| &j.app);
        for a in self.itens.iter().map(|i| &i.app).chain(dos_espacos).chain(&self.instalados) {
            if a.grupo().is_none() && !a.espaco() && !self.icones.contains_key(&a.id) {
                self.icones.insert(a.id.clone(), None);
                v.push(a.clone());
            }
        }
        v
    }

    pub fn app(&self, id: &str) -> Option<App> {
        self.itens.iter().map(|i| &i.app).chain(&self.instalados).find(|a| a.id == id).cloned().or_else(|| self.espacos.iter().map(Espaco::app).find(|a| a.id == id))
    }

    pub fn janelas_de(&self, id: &str) -> Vec<Janela> {
        self.itens.iter().find(|i| i.app.id == id).map(|i| i.janelas.clone()).unwrap_or_default()
    }

    pub fn janelas_do_exe(&self, exe: &str) -> Vec<Janela> {
        self.janelas.iter().filter(|j| j.exe.as_ref().is_some_and(|e| e.as_os_str().eq_ignore_ascii_case(exe))).map(|j| j.id).collect()
    }

    /// Tudo por que o app pode ser conhecido no som: o id, o executável dele e os das janelas.
    pub fn nomes(&self, id: &str) -> Vec<String> {
        let js = self.janelas_de(id);
        let exe = |e: &Option<std::path::PathBuf>| e.as_ref().map(|e| e.to_string_lossy().into_owned());
        let das_janelas = self.janelas.iter().filter(|j| js.contains(&j.id)).flat_map(|j| [j.aumid.clone(), exe(&j.exe)]);
        [Some(id.to_string()), self.app(id).and_then(|a| exe(&a.exe))].into_iter().chain(das_janelas).flatten().collect()
    }

    /// Fechado abre; atrás vem para a frente; na frente minimiza, ou passa para a próxima janela do app.
    pub fn clique(&self, id: &str) -> Fazer {
        let js = self.janelas_de(id);
        let ativa = self.janelas.iter().find(|j| j.ativa && js.contains(&j.id)).map(|j| j.id);
        match (ativa, js.as_slice()) {
            (_, []) => self.app(id).map_or(Fazer::Nada, Fazer::Abrir),
            (Some(a), [_]) => Fazer::Minimizar(a),
            (Some(a), _) => {
                let i = js.iter().position(|j| *j == a).unwrap_or(0);
                Fazer::Ativar(js[(i + 1) % js.len()])
            }
            (None, _) => Fazer::Ativar(self.recentes.iter().copied().find(|r| js.contains(r)).unwrap_or(js[0])),
        }
    }

    /// As janelas para o Alt+Tab, a de uso mais recente primeiro, e por qual começar. `em_ordem` são todas da frente
    /// para trás: desempata as que não foram usadas desde que a Doca abriu.
    pub fn para_trocar(&self, em_ordem: &[Janela]) -> (Vec<Aberta>, usize) {
        let lugar = |v: &[Janela], j: Janela| v.iter().position(|o| *o == j).unwrap_or(usize::MAX);
        let mut js: Vec<&JanelaInfo> = self.janelas.iter().collect();
        js.sort_by_key(|j| (!j.ativa, lugar(&self.recentes, j.id), lugar(em_ordem, j.id)));
        let inicio = usize::from(js.len() > 1 && js[0].ativa);
        let aberta = |j: &JanelaInfo| {
            let i = self.itens.iter().find(|i| i.janelas.contains(&j.id));
            let app = i.map_or_else(|| App { id: String::new(), nome: j.titulo.clone(), exe: None }, |i| i.app.clone());
            Aberta { janela: j.id, titulo: j.titulo.clone(), minimizada: j.minimizada, app, icone: i.and_then(|i| i.icone.clone()) }
        };
        (js.into_iter().map(aberta).collect(), inicio)
    }

    pub fn fixado(&self, id: &str) -> bool {
        self.fixados.iter().any(|a| a.id == id)
    }
    pub fn fixar(&mut self, id: &str) {
        if !self.fixado(id) {
            self.fixados.extend(self.app(id));
        }
    }
    pub fn desafixar(&mut self, id: &str) {
        self.fixados.retain(|a| a.id != id);
    }
    /// Os apps de um grupo da dock que ainda estão instalados.
    pub fn do_grupo(&self, nome: &str) -> Vec<App> {
        let ids = self.pastas.iter().find(|p| p.nome == nome).map(|p| p.apps.as_slice()).unwrap_or_default();
        ids.iter().filter_map(|id| self.app(id)).collect()
    }
    /// O que o menu de cada grupo mostra.
    pub fn grupos(&self) -> HashMap<String, Vec<Recente>> {
        let nomes = self.fixados.iter().filter_map(App::grupo);
        nomes.map(|n| (n.to_string(), self.do_grupo(n).into_iter().map(|a| Recente { nome: a.nome, alvo: a.id }).collect())).collect()
    }
    /// As pastas do launchpad mudaram: o grupo renomeado continua na dock, o desfeito sai.
    pub fn trocar_pastas(&mut self, novas: Vec<PastaLaunchpad>) {
        let antes = std::mem::replace(&mut self.pastas, novas);
        let novas = &self.pastas;
        let fixados = std::mem::take(&mut self.fixados).into_iter().filter_map(|a| {
            let Some(nome) = a.grupo() else { return Some(a) };
            if novas.iter().any(|p| p.nome == nome) {
                return Some(a);
            }
            let era = antes.iter().find(|p| p.nome == nome)?;
            novas.iter().find(|p| p.apps == era.apps).map(|p| App::de_grupo(&p.nome))
        });
        self.fixados = fixados.collect();
    }
    /// O app no lugar `n` da dock, contando de 1.
    pub fn numero(&self, n: u8) -> Option<String> {
        self.itens.get(usize::from(n).checked_sub(1)?).map(|i| i.app.id.clone())
    }
    /// Põe na dock, ou tira se já está.
    pub fn alternar(&mut self, app: App) {
        if self.fixado(&app.id) {
            self.desafixar(&app.id);
        } else {
            self.fixados.push(app);
        }
    }
    /// Quem não estava fixado e entrou no meio deles passa a estar.
    pub fn reordenar(&mut self, ids: &[String]) {
        ids.iter().for_each(|i| self.fixar(i));
        self.fixados.sort_by_key(|a| ids.iter().position(|i| *i == a.id).unwrap_or(usize::MAX));
    }
}

pub fn lixeira() -> App {
    App { id: LIXEIRA.into(), nome: t("Lixeira").into(), exe: None }
}

pub const LADO: usize = 128;

/// Uma placa clara de cantos redondos.
pub fn placa() -> Vec<u8> {
    let mut bgra = vec![0u8; LADO * LADO * 4];
    for y in 0..LADO {
        for x in 0..LADO {
            let fora = |v: usize| ((v as f32 + 0.5 - 64.0).abs() - 58.0 + 27.0).max(0.0);
            let a = (27.5 - fora(x).hypot(fora(y))).clamp(0.0, 1.0) * 0.30;
            bgra[(y * LADO + x) * 4..][..4].fill((a * 255.0) as u8);
        }
    }
    bgra
}

/// Até quatro ícones de `LADO` pixels sobre a placa.
fn mosaico(partes: &[Arc<Imagem>]) -> Imagem {
    // Um pixel em cada três de cada ícone vira a média do quadrado em volta.
    const PEQUENO: usize = 42;
    let mut bgra = placa();
    for (i, p) in partes.iter().enumerate().filter(|(_, p)| p.bgra.len() == LADO * LADO * 4) {
        let (x0, y0) = (18 + i % 2 * 50, 18 + i / 2 * 50);
        for y in 0..PEQUENO {
            for x in 0..PEQUENO {
                let em = |c: usize| (0..9).map(|k| u32::from(p.bgra[((y * 3 + k / 3) * LADO + x * 3 + k % 3) * 4 + c])).sum::<u32>() / 9;
                let (d, a) = (((y0 + y) * LADO + x0 + x) * 4, em(3));
                for c in 0..4 {
                    bgra[d + c] = (em(c) + u32::from(bgra[d + c]) * (255 - a) / 255).min(255) as u8;
                }
            }
        }
    }
    Imagem { largura: LADO as u32, altura: LADO as u32, bgra }
}

/// O "(3)" que programas de conversa e páginas põem no começo do título.
fn contagem(titulo: &str) -> Option<u32> {
    let (n, _) = titulo.strip_prefix('(')?.split_once(')')?;
    n.trim_end_matches('+').parse().ok().filter(|n| *n > 0)
}

#[cfg(test)]
mod testes {
    use super::*;
    fn app(id: &str) -> App {
        App { id: id.into(), nome: id.into(), exe: None }
    }
    fn jan(id: Janela, dono: &str, ativa: bool) -> JanelaInfo {
        JanelaInfo { id, titulo: String::new(), exe: None, aumid: Some(dono.into()), minimizada: false, ativa }
    }

    #[test]
    fn os_nomes_do_app_no_som() {
        let mut e = Estado { fixados: vec![App { exe: Some(r"C:\Discord\Update.exe".into()), ..app("Discord") }, app("Loja!App")], ..Default::default() };
        let j = |id, exe: &str, aumid: &str| JanelaInfo { exe: Some(exe.into()), aumid: Some(aumid.into()), ..jan(id, "", false) };
        e.janelas(vec![j(1, r"C:\Discord\app-1\Discord.exe", "discord"), j(2, r"C:\outro.exe", "outro")]);
        e.dock();
        assert_eq!(e.nomes("Discord"), ["Discord", r"C:\Discord\Update.exe", "discord", r"C:\Discord\app-1\Discord.exe"]);
        assert_eq!(e.nomes("Loja!App"), ["Loja!App"]);
    }

    #[test]
    fn o_que_cada_clique_faz() {
        let mut e = Estado { fixados: vec![app("a"), app("b"), app("c")], ..Default::default() };
        e.janelas(vec![jan(1, "a", false), jan(2, "a", true), jan(3, "b", false)]);
        e.janelas(vec![jan(1, "a", false), jan(2, "a", false), jan(3, "b", true)]);
        e.dock();
        assert_eq!(e.clique("a"), Fazer::Ativar(2));
        assert_eq!(e.clique("b"), Fazer::Minimizar(3));
        assert_eq!(e.clique("c"), Fazer::Abrir(app("c")));
        assert_eq!(e.clique("?"), Fazer::Nada);
        e.janelas(vec![jan(1, "a", false), jan(2, "a", true)]);
        e.dock();
        assert_eq!(e.clique("a"), Fazer::Ativar(1));
    }

    #[test]
    fn marcas_das_janelas_e_do_titulo() {
        assert_eq!(["(3) Conversas", "(99+) Correio", "(0) Nada", "(rascunho) Texto", "Foto (2).png", "("].map(contagem), [Some(3), Some(99), None, None, None, None]);
        let mut e = Estado { fixados: vec![app("a"), app("b")], ..Default::default() };
        e.janelas(vec![jan(1, "a", false), JanelaInfo { titulo: "(2) x".into(), ..jan(2, "a", false) }]);
        e.marcas.insert(1, Marca { progresso: Some(doca_tipos::Progresso::Normal(0.5)), ..Default::default() });
        let marcas: Vec<Marca> = e.dock().iter().map(|i| i.marca.clone()).collect();
        assert_eq!(marcas, [Marca { contagem: Some(2), selo: None, progresso: Some(doca_tipos::Progresso::Normal(0.5)) }, Marca::default()]);
        assert_eq!((e.numero(2).as_deref(), e.numero(3), e.numero(0)), (Some("b"), None, None));
    }

    #[test]
    fn grupo_segue_a_pasta_do_launchpad() {
        let pasta = |nome: &str, apps: &[&str]| PastaLaunchpad { nome: nome.into(), apps: apps.iter().map(|a| a.to_string()).collect() };
        let mut e = Estado { fixados: vec![App::de_grupo("Jogos"), app("z")], instalados: vec![app("a"), app("b")], pastas: vec![pasta("Jogos", &["a", "sumido", "b"])], ..Default::default() };
        assert_eq!(e.do_grupo("Jogos"), [app("a"), app("b")]);
        assert!(e.dock()[0].icone.is_some() && !e.faltam_icones().iter().any(|a| a.grupo().is_some()));
        e.trocar_pastas(vec![pasta("Diversão", &["a", "sumido", "b"])]);
        assert_eq!(e.fixados, [App::de_grupo("Diversão"), app("z")]);
        e.trocar_pastas(vec![pasta("Diversão", &["a", "b"])]);
        assert_eq!(e.grupos()["Diversão"].len(), 2);
        e.trocar_pastas(vec![]);
        assert_eq!(e.fixados, [app("z")]);
    }

    #[test]
    fn o_mosaico_poe_cada_icone_no_seu_canto() {
        let cheia = |cor: [u8; 4]| Arc::new(Imagem { largura: 128, altura: 128, bgra: cor.repeat(128 * 128) });
        let m = mosaico(&[cheia([255, 0, 0, 255]), cheia([0, 255, 0, 255])]);
        let em = |x: usize, y: usize| &m.bgra[(y * LADO + x) * 4..][..4];
        assert_eq!((em(30, 30), em(90, 30), em(0, 0)), (&[255, 0, 0, 255][..], &[0, 255, 0, 255][..], &[0; 4][..]));
        assert!(em(90, 90)[3] > 50 && em(90, 90)[3] < 100);
    }

    #[test]
    fn arrastar_para_os_fixados_fixa() {
        let mut e = Estado { fixados: vec![app("a"), app("b")], instalados: vec![app("x")], ..Default::default() };
        e.reordenar(&["a".into(), "x".into(), "b".into()]);
        assert_eq!(e.fixados, [app("a"), app("x"), app("b")]);
        e.alternar(lixeira());
        assert!(e.fixado(LIXEIRA));
        e.alternar(lixeira());
        assert!(!e.fixado(LIXEIRA));
    }

    #[test]
    fn fixar_reordenar_e_pedir_icone_uma_vez() {
        let mut e = Estado { fixados: vec![app("a"), app("b")], instalados: vec![app("b"), app("c")], ..Default::default() };
        e.fixar("c");
        e.fixar("c");
        e.fixar("sumido");
        e.reordenar(&["c".into(), "a".into(), "b".into()]);
        e.desafixar("a");
        assert_eq!(e.fixados, [app("c"), app("b")]);
        e.dock();
        assert_eq!(e.faltam_icones(), [app("c"), app("b")]);
        assert!(e.faltam_icones().is_empty());
    }
}
