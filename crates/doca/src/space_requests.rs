//! What the dock asks for spaces.
use crate::{confirm, failed, spaces, Doca, Event};
use doca_i18n::tf;
use doca_types::{Space, SpaceRequest};
use std::sync::atomic::Ordering;

impl Doca {
    pub fn request_space(&mut self, p: SpaceRequest) {
        let r = match p {
            SpaceRequest::Save => self.state.save_space(spaces::open_ones(&self.state.items)),
            SpaceRequest::Refresh(id) => self.state.update_space(&id, spaces::open_ones(&self.state.items)),
            SpaceRequest::Rename(id, name) => {
                self.state.rename_space(&id, &name);
                Ok(())
            }
            SpaceRequest::Erase(id) => {
                let Some(e) = self.state.space(&id).cloned() else { return };
                let f = self.queue.clone();
                std::thread::spawn(move || {
                    if confirm(&tf("Apagar o espaço {}?\nAs janelas abertas continuam como estão.", &[&e.name])) {
                        f.put(Event::DeleteSpace(e));
                    }
                });
                return;
            }
        };
        match r {
            Ok(()) => self.save(),
            Err(e) => _ = std::thread::spawn(move || failed(&e)),
        }
    }

    pub fn reassemble(&self, e: Space) {
        if self.reassembling.swap(true, Ordering::AcqRel) {
            return;
        }
        self.docks.iter().for_each(|d| d.opening(&e.app().id));
        let (free, pinned_apps, installed) = (spaces::Busy(self.reassembling.clone()), self.state.pinned_apps.clone(), self.state.installed.clone());
        std::thread::spawn(move || {
            let were_missing = spaces::reassemble(&e, &pinned_apps, &installed, doca_apps::open);
            // Before the message, which waits for the person.
            drop(free);
            if !were_missing.is_empty() {
                failed(&tf("{}: não deu para pôr no lugar {}.", &[&e.name, &were_missing.join(", ")]));
            }
        });
    }
}
