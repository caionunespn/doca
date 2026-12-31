//! The widgets on the desktop: what the person put there, and what they take out of the bar and the panel.
use super::*;
use doca_widgets::models;

/// Between one reading of the devices' charge and the next.
const CHARGES: Duration = Duration::from_secs(300);

impl Doca {
    pub(super) fn manner(&self) -> Manner {
        Manner { appearance: self.options.appearance, texture: self.texture }
    }

    /// The ones that come with Doca aren't in the folder.
    pub(super) fn package(&self, id: &str) -> Option<doca_store::Package> {
        models::get(id).or_else(|| self.shelf.get(id))
    }

    /// Everything again, from what is in the options. One whose item is missing stays there, in case it comes back.
    pub(super) fn show_widgets(&mut self) {
        self.widgets_at(None);
    }
    /// With the places that came from a file.
    pub(super) fn widgets_at(&mut self, board: Option<Board>) {
        let items = self.store.widgets.iter().filter_map(|p| Item::new(p, self.package(&p.item)?)).collect();
        self.desk.show(items, board.as_ref());
        self.duties_changed();
    }

    fn duties_changed(&mut self) {
        let d = self.desk.duties();
        if std::mem::replace(&mut self.duties, d) != d {
            self.docks.iter().for_each(|k| k.leave(d));
            self.panel.month(!d.calendar);
        }
        if !self.desk.wants_devices() {
            self.asks_devices = None;
        } else if self.asks_devices.is_none() {
            let lives = Arc::new(());
            let (looks, f) = (Arc::downgrade(&lives), self.queue.clone());
            std::thread::spawn(move || {
                while looks.strong_count() > 0 {
                    f.put(Event::Devices(doca_controls::device_charges()));
                    std::thread::sleep(CHARGES);
                }
            });
            self.asks_devices = Some(lives);
        }
    }

    /// The dock and the bar may have gone somewhere else.
    pub(super) fn around(&self) {
        let of = |(d, m): (&Dock, &isize)| {
            let [icons, clock] = d.bars();
            [(*m, DOCK, icons), (*m, BAR, clock)]
        };
        self.desk.around(&self.docks.iter().zip(&self.monitors).flat_map(of).collect::<Vec<_>>());
    }

    fn placed(&mut self, key: u32) -> Option<&mut Placed> {
        self.store.widgets.iter_mut().find(|p| p.key == key)
    }

    pub(super) fn widget_action(&mut self, a: WidgetAction) {
        match a {
            WidgetAction::Blocks => return self.save(),
            WidgetAction::Music(a) => {
                _ = self.age.send(match a {
                    PieceAction::Play => ControlCommand::PlayPause,
                    PieceAction::Back => ControlCommand::Previous,
                    PieceAction::Forward => ControlCommand::NextOne,
                });
                return;
            }
            WidgetAction::Form(k, full) => _ = self.placed(k).map(|p| p.full = full),
            WidgetAction::Leaves(k, on) => _ = self.placed(k).map(|p| p.leaves_doca = on),
            WidgetAction::Option(k, id, on) => _ = self.placed(k).map(|p| p.options.insert(id, on)),
            WidgetAction::Removed(k) => self.store.widgets.retain(|p| p.key != k),
        }
        self.show_widgets();
        self.save();
        self.show_shop();
    }

    /// Puts one more on the screen, in a free place. `false` if none is left.
    pub(super) fn add_widget(&mut self, id: &str, full: bool) -> bool {
        // The keys of the removed ones aren't used again while there are others, or its notes would go to another.
        let key = self.store.widgets.iter().map(|p| p.key).max().unwrap_or(BAR) + 1;
        let mut p = Placed { key, item: id.into(), full, leaves_doca: false, options: Default::default() };
        let Some(i) = self.package(id).and_then(|k| Item::new(&p, k)) else { return false };
        if !self.desk.has_room(i.size(false)) {
            return false;
        }
        p.leaves_doca = doca_widgets::plan::starts_leaving(&i);
        self.store.widgets.push(p);
        self.show_widgets();
        self.save();
        true
    }
}
