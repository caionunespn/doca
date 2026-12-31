//! What the store changes in the running Doca. Everything here happens in the interface's thread.
use super::*;
use crate::theme::{self, Before};
use crate::wallpaper::{self, say};
use doca_store::Package;
use smooth_shapes::color::Look;

impl Doca {
    /// At startup and before the docks: ends a trial that was cut short and puts on the theme in use.
    pub(super) fn start_store(&mut self) {
        if self.file.is_some() {
            if let Some(b) = self.notes.trying() {
                // Closing between keeping the theme and forgetting the trial leaves both: the trial wins, whole.
                self.options.appearance = b.appearance;
                self.store.theme = b.theme.clone();
                self.notes.give_back(&b);
                self.save();
                self.notes.undone();
            }
        }
        let p = self.theme_in_use();
        self.wear(p.as_ref());
    }

    fn theme_in_use(&self) -> Option<Package> {
        self.shelf.get(self.store.theme.as_deref()?).filter(|p| matches!(p.content, Content::Theme(_)))
    }

    /// The colors, the font and the icons, in what is painted from now on.
    fn wear(&mut self, p: Option<&Package>) {
        let spec = p.and_then(|p| match &p.content {
            Content::Theme(t) => Some(&**t),
            _ => None,
        });
        self.texture = spec.map_or(Texture::Smooth, |t| t.texture);
        Look::wear(spec.and_then(theme::look));
        self.gfx.shared.set_face(theme::face(spec.map_or(ThemeFont::Standard, |t| t.font)));
        let before = self.theme_icons.clone_now();
        self.theme_icons.wear(p);
        let changed: Vec<App> = self.state.known().filter(|a| self.theme_icons.has(a) || before.has(a)).cloned().collect();
        // The old one stays on the screen until the new one arrives.
        for a in changed {
            _ = self.ask_icon.send(a);
        }
    }

    fn put_on(&mut self, p: Option<&Package>, a: Appearance) {
        self.wear(p);
        self.apply(Options { appearance: a, ..self.options });
        self.settle_in(true);
    }

    /// Nothing is saved but what there was before.
    pub(super) fn try_theme(&mut self, p: Package) -> std::result::Result<(), String> {
        let Content::Theme(spec) = &p.content else { return Err(t("Este item não é um tema.").into()) };
        // Side by side with another Doca, the wallpaper and the notes are the other one's.
        if self.file.is_some() {
            let now = || Before { appearance: self.options.appearance, theme: self.store.theme.clone(), walls: wallpaper::read().filter(wallpaper::Walls::can_return) };
            let before = self.notes.begin(now).map_err(|e| e.to_string())?;
            // Where Windows is the one choosing the picture, not even the file is written.
            match (&before.walls, before.walls.as_ref().and_then(|_| self.notes.picture(&p))) {
                (Some(w), Some(picture)) => say(wallpaper::set(&w.all(&picture))),
                // The theme tried before this one may have changed it.
                (Some(w), None) if self.trial.is_some() => say(wallpaper::set(w)),
                _ => {}
            }
        }
        let a = theme::appearance(spec);
        if self.trial.is_none() {
            self.untried = self.options.appearance;
        }
        self.put_on(Some(&p), a);
        self.trial = Some(p);
        Ok(())
    }

    pub(super) fn keep_theme(&mut self) -> std::result::Result<(), String> {
        let Some(p) = &self.trial else { return Ok(()) };
        let old = self.shelf.get(&p.info.id);
        self.shelf.install(p)?;
        let was = self.store.theme.replace(p.info.id.clone());
        if let Err(e) = self.try_save() {
            // Still a trial, and it can still be undone.
            let back = match &old {
                Some(o) => self.shelf.install(o),
                None => self.shelf.remove(&p.info.id).map_err(|e| e.to_string()),
            };
            self.store.theme = was;
            return Err(back.err().map_or(e.clone(), |b| format!("{e}. {b}")));
        }
        self.trial = None;
        // Only after it is saved: closing here gives the old theme back, and never half of each.
        self.notes.keep();
        self.notes.sweep(wallpaper::read().as_ref());
        Ok(())
    }

    /// Ends the trial with everything as it was.
    pub(super) fn end_trial(&mut self) {
        if self.trial.take().is_none() {
            return;
        }
        let p = self.theme_in_use();
        // Without a file, the notes belong to the other Doca.
        let Some(b) = self.file.as_ref().and_then(|_| self.notes.trying()) else { return self.put_on(p.as_ref(), self.untried) };
        self.notes.give_back(&b);
        self.put_on(p.as_ref(), b.appearance);
        self.save();
        self.notes.undone();
        // The person may have let the theme's picture take the place of Windows' own, and that one stays.
        self.notes.sweep(wallpaper::read().as_ref());
    }

    pub(super) fn remove_theme(&mut self) -> std::result::Result<(), String> {
        self.end_trial();
        let Some(id) = self.store.theme.clone() else { return Ok(()) };
        let worn = self.theme_in_use().and_then(|p| match &p.content {
            Content::Theme(t) => Some(theme::appearance(t)),
            _ => None,
        });
        let mut a = self.options.appearance;
        if let Some(b) = self.notes.before_themes() {
            // What the person changed after the theme is theirs.
            if worn == Some(a) {
                a = b.appearance;
            }
            self.notes.give_back(&b);
        }
        self.store.theme = None;
        self.put_on(None, a);
        self.save();
        self.notes.forget();
        self.shelf.remove(&id).map_err(|e| e.to_string())
    }

    /// A newer version of the theme in use. What the person changed since stays.
    pub(super) fn renew_theme(&mut self, p: &Package, old: Appearance, new: Appearance) {
        let a = if self.options.appearance == old { new } else { self.options.appearance };
        if let Some(w) = wallpaper::read().filter(|w| self.notes.has_ours(w)) {
            if let Some(picture) = self.notes.picture(p) {
                let w = w.swap(|p| self.notes.is_ours(p), &w.all(&picture));
                say(wallpaper::set(&w));
                self.notes.sweep(wallpaper::read().as_ref());
            }
        }
        self.put_on(Some(p), a);
        self.save();
    }

    /// After bringing the options from a file.
    pub(super) fn theme_from_file(&mut self, had: bool) {
        if let Some(b) = self.notes.before_themes().filter(|_| had && self.store.theme.is_none()) {
            self.notes.give_back(&b);
            self.notes.forget();
        }
        let p = self.theme_in_use();
        self.wear(p.as_ref());
    }
}
