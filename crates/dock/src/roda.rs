//! A roda no ícone de um programa muda só o som dele, e a etiqueta diz quanto ficou.
use crate::{Alvo, Dock, Interno, ABRE_PREVIA, SOME_VOLUME};
use doca_idioma::tf;
use doca_tipos::{AcaoDock, Volume};

pub fn texto(nome: &str, v: Volume) -> String {
    tf(if v.mudo { "{}: {}% (mudo)" } else { "{}: {}%" }, &[&nome, &(v.nivel * 100.0).round()])
}

impl Dock {
    /// O volume deste app acabou de mudar pela roda.
    pub fn volume_do_app(&self, id: &str, v: Volume) {
        let d = &self.d;
        {
            let e = &mut *d.est.borrow_mut();
            if !matches!(&e.sob, Some(Alvo::Elem(c)) if c == id) {
                return;
            }
            e.volume_app = Some((id.into(), v));
            // O cartão das janelas cobre a etiqueta; como num clique, ele só volta quando o ponteiro sair e voltar.
            e.dispensada = true;
            let _ = e.fecha_previa().and_then(|_| e.rotula());
        }
        d.para(ABRE_PREVIA);
        d.regiao();
        d.relogio(SOME_VOLUME, 1200);
    }
}

impl Interno {
    /// `false` se o ponteiro não está no ícone de um programa.
    pub(crate) fn roda_no_app(&self, x: f32, y: f32, passos: f32) -> bool {
        let id = {
            let e = self.est.borrow();
            let Some(Alvo::Elem(c)) = e.alvo_em(x, y) else { return false };
            if !e.itens.iter().any(|i| i.app.id == c && i.app.pasta().is_none() && i.app.grupo().is_none() && !i.app.espaco() && !i.app.lixeira()) {
                return false;
            }
            c
        };
        (self.acao)(AcaoDock::VolumeDoApp(id, passos));
        true
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_etiqueta_diz_quanto() {
        assert_eq!(texto("Música", Volume { nivel: 0.42, mudo: false }), "Música: 42%");
        assert_eq!(texto("Música", Volume { nivel: 0.4, mudo: true }), "Música: 40% (mudo)");
    }
}
