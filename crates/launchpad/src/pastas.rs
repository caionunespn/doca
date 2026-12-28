//! As pastas e a ordem delas entre os apps. Não desenha nem sabe o que está instalado.
use doca_idioma::t;
use doca_tipos::PastaLaunchpad;

/// O nome de uma pasta recém-criada.
pub fn nome_novo() -> String {
    t("Pasta").into()
}

pub struct Pasta {
    /// Só daqui: segue a pasta enquanto o nome e os apps mudam. O zero no começo não existe em id de app.
    pub id: String,
    pub dados: PastaLaunchpad,
}

#[derive(Default)]
pub struct Pastas {
    pub lista: Vec<Pasta>,
    feitas: usize,
}

/// Cada app numa pasta só, e nenhuma pasta com menos de dois.
fn arrumadas(pastas: &[PastaLaunchpad]) -> Vec<PastaLaunchpad> {
    let mut vistos = std::collections::HashSet::new();
    let mut v = pastas.to_vec();
    for p in &mut v {
        p.apps.retain(|a| vistos.insert(a.clone()));
        if p.nome.trim().is_empty() {
            p.nome = nome_novo();
        }
    }
    v.retain(|p| p.apps.len() > 1);
    v
}

impl Pastas {
    pub fn conjunto(&self) -> Vec<PastaLaunchpad> {
        self.lista.iter().map(|p| p.dados.clone()).collect()
    }
    /// Falso se já eram essas.
    pub fn trocar(&mut self, novas: &[PastaLaunchpad]) -> bool {
        let novas = arrumadas(novas);
        if self.conjunto() == novas {
            return false;
        }
        let mut antes = std::mem::take(&mut self.lista);
        for dados in novas {
            match antes.iter().position(|p| p.dados == dados) {
                Some(i) => self.lista.push(antes.swap_remove(i)),
                None => _ = self.criar(dados),
            }
        }
        true
    }
    fn criar(&mut self, dados: PastaLaunchpad) -> String {
        self.feitas += 1;
        let id = format!("\0pasta{}", self.feitas);
        self.lista.push(Pasta { id: id.clone(), dados });
        id
    }
    pub fn uma(&self, id: &str) -> Option<&Pasta> {
        self.lista.iter().find(|p| p.id == id)
    }
    fn mudar(&mut self, id: &str) -> Option<&mut PastaLaunchpad> {
        self.lista.iter_mut().find(|p| p.id == id).map(|p| &mut p.dados)
    }
    pub fn tem(&self, app: &str) -> bool {
        self.lista.iter().any(|p| p.dados.apps.iter().any(|a| a == app))
    }
    /// Larga `app` sobre uma pasta ou sobre outro app. Devolve a pasta em que ficou.
    pub fn juntar(&mut self, app: &str, sobre: &str) -> Option<String> {
        match self.uma(sobre) {
            Some(p) if p.dados.apps.iter().any(|a| a == app) => return Some(sobre.into()),
            None if app == sobre || self.tem(sobre) || sobre.starts_with('\0') => return None,
            _ => {}
        }
        self.tirar(app);
        if let Some(p) = self.mudar(sobre) {
            p.apps.push(app.into());
            return Some(sobre.into());
        }
        Some(self.criar(PastaLaunchpad { nome: nome_novo(), apps: vec![sobre.into(), app.into()] }))
    }
    /// A pasta que fica com um app só se desfaz.
    pub fn tirar(&mut self, app: &str) -> bool {
        let tinha = self.tem(app);
        self.lista.iter_mut().for_each(|p| p.dados.apps.retain(|a| a != app));
        self.lista.retain(|p| p.dados.apps.len() > 1);
        tinha
    }
    pub fn desfazer(&mut self, id: &str) -> bool {
        let antes = self.lista.len();
        self.lista.retain(|p| p.id != id);
        self.lista.len() < antes
    }
    /// Vazio ou igual não muda nada.
    pub fn renomear(&mut self, id: &str, nome: &str) -> bool {
        let nome = nome.trim();
        match self.mudar(id) {
            Some(p) if !nome.is_empty() && p.nome != nome => {
                p.nome = nome.into();
                true
            }
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entrada {
    /// Posição em `Modelo::itens`.
    App(usize),
    /// Posição em `Pastas::lista`.
    Pasta(usize),
}

/// Põe cada pasta antes do primeiro app de nome maior; os apps ficam na ordem em que vieram.
pub fn intercalar(apps: &[(usize, &str)], mut pastas: Vec<(usize, String)>) -> Vec<Entrada> {
    pastas.sort_by(|a, b| a.1.cmp(&b.1));
    let mut pastas = pastas.into_iter().peekable();
    let mut v = vec![];
    for &(i, nome) in apps {
        while let Some((p, _)) = pastas.next_if(|p| p.1.as_str() < nome) {
            v.push(Entrada::Pasta(p));
        }
        v.push(Entrada::App(i));
    }
    v.extend(pastas.map(|(p, _)| Entrada::Pasta(p)));
    v
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str, apps: &[&str]) -> PastaLaunchpad {
        PastaLaunchpad { nome: nome.into(), apps: apps.iter().map(|a| a.to_string()).collect() }
    }

    #[test]
    fn juntar_e_tirar() {
        let mut p = Pastas::default();
        let id = p.juntar("a", "b").unwrap();
        assert_eq!(p.conjunto(), [pasta("Pasta", &["b", "a"])]);
        assert_eq!(p.juntar("c", &id), Some(id.clone()));
        assert_eq!(p.conjunto(), [pasta("Pasta", &["b", "a", "c"])]);
        // Já dentro, nela mesma ou sobre si mesmo não repete.
        p.juntar("c", &id);
        assert!(p.juntar("x", "x").is_none() && p.juntar("x", "a").is_none());
        assert_eq!(p.conjunto()[0].apps.len(), 3);
        assert!(p.tirar("b") && !p.tirar("b"));
        assert_eq!(p.conjunto(), [pasta("Pasta", &["a", "c"])]);
        assert!(p.tirar("a") && p.lista.is_empty());
    }

    #[test]
    fn mudar_de_pasta_desfaz_a_que_sobra_com_um() {
        let mut p = Pastas::default();
        p.trocar(&[pasta("X", &["a", "b"]), pasta("Y", &["c", "d"])]);
        let y = p.lista[1].id.clone();
        p.juntar("a", &y);
        assert_eq!(p.conjunto(), [pasta("Y", &["c", "d", "a"])]);
        assert!(p.desfazer(&y) && !p.desfazer(&y));
    }

    #[test]
    fn trocar_pelo_mesmo_nao_muda_nada() {
        let mut p = Pastas::default();
        let v = [pasta("X", &["a", "b"]), pasta("", &["b", "c", "d", "c"]), pasta("Z", &["e"])];
        assert!(p.trocar(&v) && !p.trocar(&v) && !p.trocar(&p.conjunto()));
        assert_eq!(p.conjunto(), [pasta("X", &["a", "b"]), pasta("Pasta", &["c", "d"])]);
        let x = p.lista[0].id.clone();
        assert!(p.trocar(&[pasta("N", &["y", "z"]), pasta("X", &["a", "b"])]));
        assert_eq!(p.lista[1].id, x);
        assert_ne!(p.lista[0].id, x);
    }

    #[test]
    fn renomear_ignora_vazio_e_igual() {
        let mut p = Pastas::default();
        let id = p.juntar("a", "b").unwrap();
        assert!(!p.renomear(&id, "  ") && !p.renomear(&id, " Pasta ") && p.renomear(&id, " Jogos "));
        assert_eq!(p.conjunto()[0].nome, "Jogos");
    }

    #[test]
    fn pastas_em_ordem_com_os_apps() {
        use Entrada::*;
        let v = intercalar(&[(0, "agenda"), (2, "fotos"), (5, "zebra")], vec![(0, "zz".into()), (1, "musica".into()), (2, "fala".into())]);
        assert_eq!(v, [App(0), Pasta(2), App(2), Pasta(1), App(5), Pasta(0)]);
    }
}
