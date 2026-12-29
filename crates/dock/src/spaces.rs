//! The spaces menu and the little name box.
use crate::menu::Row;
use crate::{time, Choice, Internal, State};
use doca_i18n::t;
use doca_types::{App, DockAction, Side, SpaceRequest};

fn action(name: &str, a: DockAction) -> Row<Choice> {
    Row::MenuOption(name.into(), Choice::Action(a))
}

/// What you can do with a space, on its icon or in the background menu.
pub fn rows(a: &App, on_dock: bool) -> Vec<Row<Choice>> {
    let id = || a.id.clone();
    vec![
        action(t("Abrir"), DockAction::Clicked(id())),
        action(t("Atualizar com o que está aberto"), DockAction::Space(SpaceRequest::Refresh(id()))),
        Row::MenuOption(t("Renomear…").into(), Choice::Rename(a.clone())),
        if on_dock { action(t("Tirar da dock"), DockAction::Unpin(id())) } else { action(t("Pôr na dock"), DockAction::PinApp(id())) },
        Row::Dash,
        action(t("Apagar…"), DockAction::Space(SpaceRequest::Erase(id()))),
    ]
}

impl State {
    pub fn of_spaces(&self) -> Row<Choice> {
        let mut v = vec![action(t("Salvar o que está aberto"), DockAction::Space(SpaceRequest::Save))];
        if !self.spaces.is_empty() {
            v.push(Row::Dash);
        }
        v.extend(self.spaces.iter().map(|a| Row::Sub(a.name.clone(), rows(a, self.items.iter().any(|i| i.app.id == a.id)))));
        Row::Sub(t("Espaços").into(), v)
    }
}

impl crate::Dock {
    /// For the example only: the name box, without going through the menu.
    #[doc(hidden)]
    pub fn show_name(&self, a: App, where_to: (i32, i32)) {
        self.d.ask_name(a, where_to);
    }
}

impl Internal {
    /// Opens the little box where the menu was, at screen `x`, `y`.
    pub fn ask_name(&self, a: App, (x, y): (i32, i32)) {
        let amb = self.for_small_window().0;
        let at_place = |v: f32| (v * amb.scale) as i32;
        let (l, h) = (time::WIDTH, time::HEIGHT);
        let corner = match self.amb.get().side {
            Side::Bottom => (x + at_place(l / 2.0), y),
            Side::Top => (x + at_place(l / 2.0), y + at_place(h + 20.0)),
            Side::Left => (x + at_place(l + 10.0), y + at_place(h / 2.0 + 10.0)),
            Side::Right => (x - at_place(10.0), y + at_place(h / 2.0 + 10.0)),
        };
        self.open_small_box(corner, Some(a));
    }
}
