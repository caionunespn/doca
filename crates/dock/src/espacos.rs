//! O menu dos espaços e a caixinha do nome.
use crate::menu::Linha;
use crate::{tempo, Escolha, Estado, Interno};
use doca_idioma::t;
use doca_tipos::{AcaoDock, App, Lado, PedidoEspaco};

fn acao(nome: &str, a: AcaoDock) -> Linha<Escolha> {
    Linha::Opcao(nome.into(), Escolha::Acao(a))
}

/// O que se faz com um espaço, no ícone dele ou no menu do fundo.
pub fn linhas(a: &App, na_dock: bool) -> Vec<Linha<Escolha>> {
    let id = || a.id.clone();
    vec![
        acao(t("Abrir"), AcaoDock::Clicou(id())),
        acao(t("Atualizar com o que está aberto"), AcaoDock::Espaco(PedidoEspaco::Atualizar(id()))),
        Linha::Opcao(t("Renomear…").into(), Escolha::Renomear(a.clone())),
        if na_dock { acao(t("Tirar da dock"), AcaoDock::Desafixar(id())) } else { acao(t("Pôr na dock"), AcaoDock::Fixar(id())) },
        Linha::Traco,
        acao(t("Apagar…"), AcaoDock::Espaco(PedidoEspaco::Apagar(id()))),
    ]
}

impl Estado {
    pub fn dos_espacos(&self) -> Linha<Escolha> {
        let mut v = vec![acao(t("Salvar o que está aberto"), AcaoDock::Espaco(PedidoEspaco::Salvar))];
        if !self.espacos.is_empty() {
            v.push(Linha::Traco);
        }
        v.extend(self.espacos.iter().map(|a| Linha::Sub(a.nome.clone(), linhas(a, self.itens.iter().any(|i| i.app.id == a.id)))));
        Linha::Sub(t("Espaços").into(), v)
    }
}

impl crate::Dock {
    /// Só para o exemplo: a caixinha do nome, sem passar pelo menu.
    #[doc(hidden)]
    pub fn mostrar_nome(&self, a: App, onde: (i32, i32)) {
        self.d.pedir_nome(a, onde);
    }
}

impl Interno {
    /// Abre a caixinha onde estava o menu, em `x`, `y` da tela.
    pub fn pedir_nome(&self, a: App, (x, y): (i32, i32)) {
        let amb = self.para_janelinha().0;
        let em = |v: f32| (v * amb.escala) as i32;
        let (l, h) = (tempo::LARGURA, tempo::ALTURA);
        let canto = match self.amb.get().lado {
            Lado::Embaixo => (x + em(l / 2.0), y),
            Lado::Cima => (x + em(l / 2.0), y + em(h + 20.0)),
            Lado::Esquerda => (x + em(l + 10.0), y + em(h / 2.0 + 10.0)),
            Lado::Direita => (x - em(10.0), y + em(h / 2.0 + 10.0)),
        };
        self.abrir_caixinha(canto, Some(a));
    }
}
