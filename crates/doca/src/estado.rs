//! O que está fixado, aberto e em uso, e o que cada clique quer dizer. Sem nada de Windows aqui.
use doca_tipos::{agrupar, App, Imagem, ItemDock, ItemLaunchpad, Janela, JanelaInfo};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct Estado {
    pub fixados: Vec<App>,
    pub instalados: Vec<App>,
    pub janelas: Vec<JanelaInfo>,
    /// `None` quando já foi pedido e ainda não chegou, ou não existe.
    pub icones: HashMap<String, Option<Arc<Imagem>>>,
    itens: Vec<ItemDock>,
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
        }
        &self.itens
    }

    pub fn launchpad(&self) -> Vec<ItemLaunchpad> {
        self.instalados
            .iter()
            .map(|a| ItemLaunchpad { app: a.clone(), fixado: self.fixado(&a.id), icone: self.icones.get(&a.id).cloned().flatten() })
            .collect()
    }

    /// Os apps cujo ícone ainda não foi pedido, os da dock primeiro. Passam a contar como pedidos.
    pub fn faltam_icones(&mut self) -> Vec<App> {
        let mut v = vec![];
        for a in self.itens.iter().map(|i| &i.app).chain(&self.instalados) {
            if !self.icones.contains_key(&a.id) {
                self.icones.insert(a.id.clone(), None);
                v.push(a.clone());
            }
        }
        v
    }

    pub fn app(&self, id: &str) -> Option<App> {
        self.itens.iter().map(|i| &i.app).chain(&self.instalados).find(|a| a.id == id).cloned()
    }

    pub fn janelas_de(&self, id: &str) -> Vec<Janela> {
        self.itens.iter().find(|i| i.app.id == id).map(|i| i.janelas.clone()).unwrap_or_default()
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
    pub fn reordenar(&mut self, ids: &[String]) {
        self.fixados.sort_by_key(|a| ids.iter().position(|i| *i == a.id).unwrap_or(usize::MAX));
    }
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
