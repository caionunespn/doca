//! O que a dock pede para os espaços.
use crate::{confirma, espacos, falhou, Doca, Evento};
use doca_idioma::tf;
use doca_tipos::{Espaco, PedidoEspaco};
use std::sync::atomic::Ordering;

impl Doca {
    pub fn pedir_espaco(&mut self, p: PedidoEspaco) {
        let r = match p {
            PedidoEspaco::Salvar => self.estado.salvar_espaco(espacos::abertas(&self.estado.itens)),
            PedidoEspaco::Atualizar(id) => self.estado.atualizar_espaco(&id, espacos::abertas(&self.estado.itens)),
            PedidoEspaco::Renomear(id, nome) => {
                self.estado.renomear_espaco(&id, &nome);
                Ok(())
            }
            PedidoEspaco::Apagar(id) => {
                let Some(e) = self.estado.espaco(&id).cloned() else { return };
                let f = self.fila.clone();
                std::thread::spawn(move || {
                    if confirma(&tf("Apagar o espaço {}?\nAs janelas abertas continuam como estão.", &[&e.nome])) {
                        f.por(Evento::ApagarEspaco(e));
                    }
                });
                return;
            }
        };
        match r {
            Ok(()) => self.gravar(),
            Err(e) => _ = std::thread::spawn(move || falhou(&e)),
        }
    }

    pub fn remontar(&self, e: Espaco) {
        if self.remontando.swap(true, Ordering::AcqRel) {
            return;
        }
        self.docks.iter().for_each(|d| d.abrindo(&e.app().id));
        let (livre, fixados, instalados) = (espacos::Ocupado(self.remontando.clone()), self.estado.fixados.clone(), self.estado.instalados.clone());
        std::thread::spawn(move || {
            let faltaram = espacos::remontar(&e, &fixados, &instalados, doca_apps::abrir);
            // Antes do aviso, que espera a pessoa.
            drop(livre);
            if !faltaram.is_empty() {
                falhou(&tf("{}: não deu para pôr no lugar {}.", &[&e.nome, &faltaram.join(", ")]));
            }
        });
    }
}
