//! A roda no ícone de um programa muda só o som dele, e a etiqueta diz quanto ficou.
use crate::{Dock, Internal, Target, OPEN_PREVIEW, VOLUME_VANISHES};
use doca_i18n::tf;
use doca_types::{DockAction, Volume};

pub fn text(name: &str, v: Volume) -> String {
    tf(if v.muted { "{}: {}% (mudo)" } else { "{}: {}%" }, &[&name, &(v.level * 100.0).round()])
}

impl Dock {
    /// O volume deste app acabou de mudar pela roda.
    pub fn app_volume(&self, id: &str, v: Volume) {
        let d = &self.d;
        {
            let e = &mut *d.st.borrow_mut();
            if !matches!(&e.under_pointer, Some(Target::Elem(c)) if c == id) {
                return;
            }
            e.volume_app = Some((id.into(), v));
            // O cartão das janelas cobre a etiqueta; como num clique, ele só volta quando o ponteiro sair e voltar.
            e.dismissed = true;
            let _ = e.close_preview().and_then(|_| e.label_it());
        }
        d.dest(OPEN_PREVIEW);
        d.region();
        d.clock(VOLUME_VANISHES, 1200);
    }
}

impl Internal {
    /// `false` se o ponteiro não está no ícone de um programa.
    pub(crate) fn wheel_on_app(&self, x: f32, y: f32, steps: f32) -> bool {
        let id = {
            let e = self.st.borrow();
            let Some(Target::Elem(c)) = e.target_at(x, y) else { return false };
            if !e.items.iter().any(|i| i.app.id == c && i.app.folder().is_none() && i.app.group().is_none() && !i.app.space() && !i.app.trash()) {
                return false;
            }
            c
        };
        (self.action)(DockAction::AppVolume(id, steps));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tag_says_how_much() {
        assert_eq!(text("Música", Volume { level: 0.42, muted: false }), "Música: 42%");
        assert_eq!(text("Música", Volume { level: 0.4, muted: true }), "Música: 40% (mudo)");
    }
}
