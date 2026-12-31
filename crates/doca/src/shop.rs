//! The store while it is open: what each card says, and what happens when someone clicks. Nothing here outlives the
//! window: neither thread, nor picture, nor connection.
use super::*;
use crate::{create, theme, wallpaper};
use doca_dock::{Bar, Button, Card, CardState, Net, StoreView, Tab as StoreTab};
use doca_store::{Catalog, Entry, Package, Refused};
use doca_update::store::Signed;
use doca_update::Version;
use doca_widgets::{desk::translated, models};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::COINIT_MULTITHREADED;

type Answer<T> = std::result::Result<T, String>;

/// The catalog and its signature, as they came, for when there is no internet.
const SAVED: [&str; 2] = ["catalog.json", "catalog.sig"];

pub(super) struct Shop {
    window: doca_dock::Store,
    /// Position of the dock it opened over.
    dock: usize,
    net: Net,
    catalog: Option<Catalog>,
    pictures: HashMap<String, Arc<Image>>,
    /// What is in the computer.
    mine: Vec<(ItemInfo, Content)>,
    busy: HashSet<String>,
    failed: HashMap<String, (Want, String)>,
    /// The last theme asked for: an older one that arrives later stays out.
    trying: Option<String>,
    /// The form chosen for a widget not on the desktop yet.
    forms: HashMap<String, bool>,
    /// From a file: seen, and not installed.
    loose: Option<Package>,
    /// What went wrong, or right.
    note: Option<String>,
    /// The theme being tried has a wallpaper that didn't go on.
    wall_kept: bool,
    draft: Option<Draft>,
    lives: Arc<()>,
}

struct Draft {
    file: PathBuf,
    error: Option<String>,
    /// The item it already is, or may take the place of.
    id: Option<String>,
    /// Waiting for the person to let it take the place of another.
    asked: Option<Package>,
    _watch: Arc<()>,
}

#[derive(Debug, PartialEq)]
enum Next {
    Install,
    Ask,
    Wait,
}

impl Draft {
    /// `takes`: there is another item with this id in the computer.
    fn next(&mut self, p: &Package, takes: bool) -> Next {
        if !takes || self.id.as_ref() == Some(&p.info.id) {
            (self.id, self.asked) = (Some(p.info.id.clone()), None);
            return Next::Install;
        }
        match self.asked.replace(p.clone()) {
            Some(a) if a.info.id == p.info.id => Next::Wait,
            _ => Next::Ask,
        }
    }
}

/// Why something was downloaded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Want {
    Try,
    /// Complete, or compact.
    Add(bool),
    Update,
}

/// What comes back from the store's threads.
pub(super) enum Arrived {
    /// Whether it is the one of now, and not the one kept from last time.
    Catalog(Catalog, bool),
    NoCatalog,
    Pictures(Vec<(String, Image)>),
    Package(String, Want, Answer<Package>),
    /// From a file.
    /// With its picture, which takes too long for the thread of the interface.
    Opened(Answer<(Package, Option<Image>)>),
    Draft(PathBuf, std::result::Result<Package, Refused>),
    Note(String),
    /// The person was asked, and said yes.
    Sure(StoreRequest),
    /// The answer for this draft to take the place of the item with this id.
    DraftMay(PathBuf, String, bool),
}

fn taken(id: &str) -> String {
    tf("Já existe um item com o identificador {}", &[&id])
}
fn replaces(name: &str) -> String {
    tf("Você já tem {}, e este item fica no lugar dele. A versão que está aí não dá para baixar de novo. Substituir?", &[&name])
}

/// For the person, not for who wrote the file.
fn why(r: Refused) -> String {
    match r {
        Refused::TooBig => t("Este arquivo é maior do que a Doca aceita").into(),
        Refused::NotOne => t("Este arquivo não é um item da Doca, ou veio pela metade").into(),
        Refused::Header(e) => tf("O item tem um erro: {}", &[&e]),
        Refused::Old => t("O catálogo é mais antigo do que um já visto").into(),
        Refused::Picture(n) => tf("Uma imagem do item não serve: {}", &[&n]),
    }
}

/// Off the interface's thread.
pub(super) fn open_file(file: &Path) -> Answer<(Package, Option<Image>)> {
    if !std::fs::metadata(file).is_ok_and(|m| m.len() <= 8 << 20) {
        return Err(why(Refused::TooBig));
    }
    let bytes = std::fs::read(file).map_err(|_| why(Refused::NotOne))?;
    let p = Package::read(&bytes).map_err(why)?;
    if models::get(&p.info.id).is_some() {
        return Err(taken(&p.info.id));
    }
    _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let picture = p.picture();
    Ok((p, picture))
}

fn needs(info: &ItemInfo) -> Option<String> {
    let (wants, has) = (Version::read(&info.minimum)?, Version::read(env!("CARGO_PKG_VERSION"))?);
    (wants > has).then(|| info.minimum.clone())
}

fn read_saved(folder: &Path) -> Option<Signed> {
    let get = |n: &str| std::fs::read(folder.join(n)).ok();
    Some(Signed { catalog: get(SAVED[0])?, signature: get(SAVED[1])? }).filter(Signed::is_ours)
}

/// The catalog kept from last time, then the pictures of what is installed, then the catalog of now.
fn look(folder: PathBuf, last: u32, mine: Vec<String>, only_now: bool, still: std::sync::Weak<()>, queue: Queue) {
    let put = |a| {
        if still.strong_count() > 0 {
            queue.put(Event::Store(a));
        }
    };
    // To read pictures.
    unsafe { _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut seen = HashSet::new();
    let mut show = |c: &Catalog| {
        let fresh = |e: &&Entry| !seen.contains(&(e.info.id.clone(), e.info.version));
        let v: Vec<_> = c.items.iter().filter(fresh).filter_map(|e| Some((e.info.id.clone(), e.picture()?))).collect();
        seen.extend(c.items.iter().map(|e| (e.info.id.clone(), e.info.version)));
        if !v.is_empty() {
            put(Arrived::Pictures(v));
        }
    };
    let saved = read_saved(&folder);
    let known = saved.as_ref().and_then(|s| Catalog::read(&s.catalog, last).ok());
    if let Some(c) = known.clone().filter(|_| !only_now) {
        put(Arrived::Catalog(c.clone(), false));
        show(&c);
    }
    let shelf = Shelf::open(folder.clone());
    let listed = |id: &String| known.as_ref().is_some_and(|c| c.items.iter().any(|e| e.info.id == *id && e.thumb.is_some()));
    for id in mine.iter().filter(|id| !only_now && !listed(id)) {
        if let Some(i) = shelf.get(id).and_then(|p| p.picture()) {
            put(Arrived::Pictures(vec![(id.clone(), i)]));
        }
    }
    let now = doca_update::store::catalog().and_then(|s| Ok((Catalog::read(&s.catalog, last).map_err(why)?, s)));
    match now {
        Ok((c, s)) => {
            if saved.as_ref() != Some(&s) && still.strong_count() > 0 {
                _ = std::fs::create_dir_all(&folder);
                for (name, b) in SAVED.iter().zip([&s.catalog, &s.signature]) {
                    // Half of a new one with half of an old one doesn't pass the signature.
                    report_error(std::fs::write(folder.join(name), b).map_err(|e| e.to_string()));
                }
            }
            put(Arrived::Catalog(c.clone(), true));
            show(&c);
        }
        Err(e) => {
            eprintln!("doca: {e}");
            put(Arrived::NoCatalog);
        }
    }
}

/// From the store, checked against what the signed catalog says.
fn download(e: &Entry) -> Answer<Package> {
    let bytes = doca_update::store::package(e.release, &e.info.id, e.size, &e.digest)?;
    let p = Package::read(&bytes).map_err(why)?;
    if p.info.id != e.info.id || p.info.version != e.info.version {
        return Err(why(Refused::NotOne));
    }
    Ok(p)
}

impl Doca {
    pub(super) fn open_shop(&mut self, dock: usize) {
        if let Some(s) = &self.shop {
            return s.window.to_front();
        }
        let Some((amb, p, top_y)) = self.docks.get(dock).map(Dock::for_window) else { return };
        let f = self.queue.clone();
        let ask = Rc::new(move |r| f.put(Event::Dock(dock, DockAction::Store(r))));
        let lives = Arc::new(());
        let start = StoreView { texture: self.texture, ..Default::default() };
        match doca_dock::Store::open(&self.gfx, amb, p, top_y, start, ask) {
            Ok(window) => {
                let s = Shop {
                    window,
                    dock,
                    net: Net::Loading,
                    catalog: None,
                    pictures: HashMap::new(),
                    mine: self.in_the_computer(),
                    busy: HashSet::new(),
                    failed: HashMap::new(),
                    trying: None,
                    forms: HashMap::new(),
                    loose: None,
                    note: None,
                    wall_kept: false,
                    draft: None,
                    lives,
                };
                self.shop = Some(s);
                self.show_shop();
                self.look_at_store(false);
            }
            Err(e) => report_error(Err(e.message())),
        }
    }

    fn look_at_store(&self, only_now: bool) {
        let Some(s) = &self.shop else { return };
        let (folder, last, queue, still) = (self.notes.0.clone(), self.store.last_catalog, self.queue.clone(), Arc::downgrade(&s.lives));
        let mine = s.mine.iter().filter(|m| matches!(m.1, Content::Theme(_))).map(|m| m.0.id.clone()).collect();
        std::thread::spawn(move || look(folder, last, mine, only_now, still, queue));
    }

    fn in_the_computer(&self) -> Vec<(ItemInfo, Content)> {
        self.shelf.list().into_iter().filter_map(|i| self.shelf.get(&i.id)).map(|p| (p.info, p.content)).collect()
    }

    /// The look changed: the window wears it too.
    pub(super) fn dress_shop(&self) {
        if let Some(s) = &self.shop {
            if let Some((amb, p, _)) = self.docks.get(s.dock).or(self.docks.first()).map(Dock::for_window) {
                s.window.dress(amb, p);
            }
        }
    }

    pub(super) fn show_shop(&self) {
        if let Some(s) = &self.shop {
            s.window.view(StoreView { net: s.net, cards: self.cards(s), bar: self.bar(s), texture: self.texture });
        }
    }

    /// The file just opened, the widgets that come with Doca, the store's items and the ones only this computer has.
    fn cards(&self, s: &Shop) -> Vec<Card> {
        let mut out: Vec<Card> = vec![];
        let mut put = |info: &ItemInfo, content: &Content, mine: bool, listed: bool| {
            if out.iter().any(|c| c.info.id == info.id) {
                return;
            }
            let id = &info.id;
            let placed = self.store.widgets.iter().find(|w| w.item == *id);
            let had = s.mine.iter().find(|m| m.0.id == *id).map(|m| m.0.version);
            let state = if s.busy.contains(id) {
                CardState::Busy
            } else if let Some((_, e)) = s.failed.get(id) {
                CardState::Failed(e.clone())
            } else if self.trial.as_ref().is_some_and(|t| t.info.id == *id) {
                CardState::Trying
            } else if let Some(v) = needs(info).filter(|_| had.is_none()) {
                CardState::Needs(v)
            } else if had.is_some_and(|v| v < info.version) && listed && needs(info).is_none() {
                CardState::Newer
            } else if self.store.theme.as_ref() == Some(id) && s.loose.as_ref().is_none_or(|l| l.info.id != *id) {
                CardState::InUse
            } else if placed.is_some() {
                CardState::Added
            } else {
                CardState::New
            };
            let full = placed.map(|p| p.full).or(s.forms.get(id).copied()).unwrap_or(true);
            out.push(Card { info: info.clone(), content: content.clone(), thumb: s.pictures.get(id).cloned(), state, mine, listed, full });
        };
        let has = |id: &str| s.mine.iter().any(|m| m.0.id == id);
        if let Some(p) = &s.loose {
            put(&p.info, &p.content, has(&p.info.id), false);
        }
        for p in models::all() {
            let info = ItemInfo { name: translated(&p.info.name), description: translated(&p.info.description), ..p.info };
            put(&info, &p.content, false, true);
        }
        for e in s.catalog.iter().flat_map(|c| &c.items) {
            put(&e.info, &e.content, has(&e.info.id), true);
        }
        for (info, content) in &s.mine {
            put(info, content, true, false);
        }
        out
    }

    fn bar(&self, s: &Shop) -> Option<Bar> {
        if let Some(p) = &self.trial {
            let Content::Theme(spec) = &p.content else { return None };
            let mut buttons = vec![Button::ask(t("Voltar"), StoreRequest::Undo), Button::strong(t("Manter"), StoreRequest::Keep)];
            let line = if let Some(n) = &s.note {
                n.clone()
            } else if s.wall_kept {
                buttons.insert(0, Button::ask(t("Trocar também"), StoreRequest::Wallpaper));
                t("Papel de parede mantido").into()
            } else {
                let parts = [
                    (true, t("Cores")),
                    (spec.font != ThemeFont::Standard, t("Fonte")),
                    (spec.texture != Texture::Smooth, t("Textura")),
                    (!spec.icons.is_empty(), t("Ícones")),
                    (spec.wallpaper.is_some(), t("Papel de parede")),
                ];
                parts.iter().filter(|p| p.0).map(|p| p.1).collect::<Vec<_>>().join(" · ")
            };
            return Some(Bar { title: tf("Testando {}", &[&p.info.name]), line, buttons });
        }
        if let Some(d) = &s.draft {
            let line = d.error.clone().unwrap_or_else(|| t("O widget muda na tela a cada vez que você salva o arquivo").into());
            let name = d.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            return Some(Bar { title: name, line, buttons: vec![Button::ask(t("Concluir"), StoreRequest::Dismiss)] });
        }
        let note = s.note.clone()?;
        Some(Bar { title: note, line: String::new(), buttons: vec![Button::ask(t("Entendi"), StoreRequest::Dismiss)] })
    }

    pub(super) fn close_shop(&mut self) {
        if let Some(s) = &self.shop {
            s.window.close();
        }
    }

    fn say_in_shop(&mut self, text: String) {
        if let Some(s) = &mut self.shop {
            s.note = Some(text);
        }
    }
    fn fail_in_shop(&mut self, r: Answer<()>) {
        if let Err(e) = r {
            self.say_in_shop(e);
        }
    }

    pub(super) fn store_request(&mut self, dock: usize, r: StoreRequest) {
        if !matches!(r, StoreRequest::Open | StoreRequest::Closed) {
            let Some(s) = &mut self.shop else { return };
            s.note = None;
        }
        match r {
            StoreRequest::Open => return self.open_shop(dock),
            StoreRequest::Closed => {
                // Letting go of the window ends its threads too.
                self.shop = None;
                doca_widgets::draw::drop_cover();
                self.end_trial();
                return self.gfx.trim();
            }
            StoreRequest::Reload => {
                if let Some(s) = &mut self.shop {
                    s.net = Net::Loading;
                }
                self.look_at_store(true);
            }
            StoreRequest::Try(id) => self.get(id, Want::Try),
            StoreRequest::Add(id, full) => match self.replaced(self.shop.as_ref().and_then(|s| s.loose.as_ref()).filter(|p| p.info.id == id)) {
                Some(name) => return self.ask_replace(&name, StoreRequest::Add(id, full)),
                None => self.get(id, Want::Add(full)),
            },
            StoreRequest::Update(id) => self.get(id, Want::Update),
            StoreRequest::Keep => match self.replaced(self.trial.as_ref()) {
                Some(name) => return self.ask_replace(&name, StoreRequest::Keep),
                None => self.keep_in_shop(),
            },
            StoreRequest::Undo => self.end_trial(),
            StoreRequest::Wallpaper => {
                self.ask_first(t("A Doca não consegue devolver depois o papel de parede que está aí agora. Usar o papel do tema mesmo assim?").into(), StoreRequest::Wallpaper);
                return;
            }
            StoreRequest::Form(id, full) => {
                if let Some(s) = &mut self.shop {
                    s.forms.insert(id.clone(), full);
                }
                let here = self.store.widgets.iter_mut().filter(|w| w.item == id).map(|w| w.full = full).count();
                if here > 0 {
                    self.show_widgets();
                    self.save();
                }
            }
            StoreRequest::TakeOff(id) => self.take_off(&id),
            StoreRequest::Remove(id) => {
                let listed = self.shop.as_ref().and_then(|s| s.catalog.as_ref()).is_some_and(|c| c.items.iter().any(|e| e.info.id == id));
                if !listed {
                    // Nobody else has it.
                    let name = self.shelf.get(&id).map_or(id.clone(), |p| p.info.name);
                    return self.ask_first(tf("Remover {}? Este item não está na loja, então não dá para baixar de novo.", &[&name]), StoreRequest::Remove(id));
                }
                self.remove_item(&id);
            }
            StoreRequest::Export(id) => {
                let Some(p) = self.shelf.get(&id) else { return };
                self.in_shop_thread(move || {
                    let Some(file) = backup::ask_file("doca", Some(&format!("{id}.doca"))) else { return Ok(None) };
                    let bytes = p.write().map_err(why)?;
                    std::fs::write(&file, bytes).map_err(|e| tf("Não deu para salvar o arquivo: {}", &[&e]))?;
                    Ok(Some(t("Arquivo salvo").into()))
                });
            }
            StoreRequest::Send(id) => {
                let p = self.shelf.get(&id);
                if let (None, Some(s)) = (&p, &self.shop) {
                    s.window.tab(StoreTab::Mine);
                }
                self.in_shop_thread(move || {
                    if let (Some(p), Some(folder)) = (p, create::folder()) {
                        let file = folder.join(format!("{}.doca", p.info.id));
                        let bytes = p.write().map_err(why)?;
                        std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&file, bytes)).map_err(|e| tf("Não deu para salvar o arquivo: {}", &[&e]))?;
                        doca_apps::show_folder(&App { id: String::new(), name: p.info.name.clone(), exe: Some(file) })?;
                    }
                    doca_apps::open_page(Page::Community)?;
                    Ok(None)
                });
            }
            StoreRequest::Import => {
                let f = self.queue.clone();
                std::thread::spawn(move || {
                    if let Some(file) = backup::ask_file("doca", None) {
                        f.put(Event::Store(Arrived::Opened(open_file(&file))));
                    }
                });
            }
            StoreRequest::SaveLook(name, author) => self.save_look(&name, &author),
            StoreRequest::NewWidget => self.new_widget(),
            StoreRequest::Dismiss => {
                if let Some(s) = &mut self.shop {
                    s.draft = None;
                }
            }
        }
        self.show_shop();
    }

    /// The answer, if there is one, shows in the window.
    fn in_shop_thread(&self, f: impl FnOnce() -> Answer<Option<String>> + Send + 'static) {
        let queue = self.queue.clone();
        std::thread::spawn(move || match f() {
            Ok(None) => {}
            Ok(Some(s)) | Err(s) => queue.put(Event::Store(Arrived::Note(s))),
        });
    }
    fn keep_in_shop(&mut self) {
        let r = self.keep_theme();
        self.fail_in_shop(r);
        self.count_again();
    }
    /// The name of the installed item this one would take the place of, when it isn't the store's.
    fn replaced(&self, p: Option<&Package>) -> Option<String> {
        let p = p?;
        let entry = self.shop.as_ref().and_then(|s| s.catalog.as_ref()).and_then(|c| c.items.iter().find(|e| e.info.id == p.info.id));
        if entry.is_some_and(|e| e.info == p.info && e.content == p.content) {
            return None;
        }
        self.shelf.get(&p.info.id).filter(|old| old != p).map(|old| old.info.name)
    }
    fn ask_replace(&self, name: &str, r: StoreRequest) {
        self.ask_first(replaces(name), r);
    }
    fn ask_first(&self, text: String, r: StoreRequest) {
        self.ask(text, |yes| yes.then_some(Arrived::Sure(r)));
    }
    fn ask(&self, text: String, then: impl FnOnce(bool) -> Option<Arrived> + Send + 'static) {
        if let Some(s) = &self.shop {
            s.window.wait();
        }
        let queue = self.queue.clone();
        std::thread::spawn(move || {
            if let Some(a) = then(confirm(&text)) {
                queue.put(Event::Store(a));
            }
        });
    }

    fn count_again(&mut self) {
        let mine = self.in_the_computer();
        if let Some(s) = &mut self.shop {
            // Installed, it's no longer only a file someone opened.
            s.loose.take_if(|l| mine.iter().any(|m| m.0 == l.info && m.1 == l.content));
            s.mine = mine;
        }
    }

    /// The item from where it is nearest: with Doca, in the file just opened, in the computer or in the store.
    fn get(&mut self, id: String, want: Want) {
        let Some(s) = &mut self.shop else { return };
        if s.busy.contains(&id) {
            return;
        }
        // Trying again is for what failed, and not for what the button does the first time.
        let want = s.failed.remove(&id).map_or(want, |f| if f.0 == Want::Update { f.0 } else { want });
        if want == Want::Try {
            s.trying = Some(id.clone());
        }
        let entry = s.catalog.as_ref().and_then(|c| c.items.iter().find(|e| e.info.id == id)).cloned();
        let loose = s.loose.clone().filter(|p| p.info.id == id);
        let near = if want == Want::Update { None } else { loose.or_else(|| self.package(&id)) };
        let Some(s) = &mut self.shop else { return };
        match (near, entry) {
            (Some(p), _) => self.got(id, want, Ok(p)),
            (None, Some(e)) => {
                s.busy.insert(id.clone());
                let (queue, still) = (self.queue.clone(), Arc::downgrade(&s.lives));
                std::thread::spawn(move || {
                    let r = download(&e);
                    if still.strong_count() > 0 {
                        queue.put(Event::Store(Arrived::Package(id, want, r)));
                    }
                });
            }
            (None, None) => {}
        }
    }

    fn got(&mut self, id: String, want: Want, r: Answer<Package>) {
        let Some(s) = &mut self.shop else { return };
        s.busy.remove(&id);
        if want == Want::Try && s.trying.as_ref() != Some(&id) {
            return;
        }
        let done = r.and_then(|p| match want {
            Want::Try => {
                let walled = matches!(&p.content, Content::Theme(t) if t.wallpaper.is_some());
                self.try_theme(p)?;
                let kept = walled && self.notes.trying().is_some_and(|b| b.walls.is_none());
                _ = self.shop.as_mut().map(|s| s.wall_kept = kept);
                Ok(())
            }
            Want::Add(full) => {
                if models::get(&id).is_none() {
                    self.shelf.install(&p)?;
                }
                if !self.add_widget(&id, full) {
                    self.say_in_shop(t("Não há espaço livre na tela para mais este widget").into());
                }
                Ok(())
            }
            Want::Update => self.update_item(&p),
        });
        if let (Err(e), Some(s)) = (done, &mut self.shop) {
            s.failed.insert(id, (want, e));
        }
        self.count_again();
    }

    fn update_item(&mut self, p: &Package) -> Answer<()> {
        let before = self.shelf.get(&p.info.id);
        self.shelf.install(p)?;
        match (&p.content, before.map(|b| b.content)) {
            (Content::Theme(new), Some(Content::Theme(old))) if self.store.theme.as_ref() == Some(&p.info.id) && self.trial.is_none() => {
                self.renew_theme(p, theme::appearance(&old), theme::appearance(new));
            }
            (Content::Widget(_), _) => self.show_widgets(),
            _ => {}
        }
        Ok(())
    }

    fn take_off(&mut self, id: &str) {
        self.store.widgets.retain(|w| w.item != id);
        self.show_widgets();
        self.save();
    }

    fn remove_item(&mut self, id: &str) {
        let r = if self.store.theme.as_deref() == Some(id) {
            self.remove_theme()
        } else {
            self.take_off(id);
            self.shelf.remove(id).map_err(|e| e.to_string())
        };
        self.fail_in_shop(r);
        self.count_again();
    }

    fn save_look(&mut self, name: &str, author: &str) {
        let Some((_, p, _)) = self.docks.first().map(Dock::for_window) else { return };
        let worn = self.trial.clone().or_else(|| self.shelf.get(self.store.theme.as_deref()?));
        let worn = worn.as_ref().and_then(|p| match &p.content {
            Content::Theme(t) => Some(&**t),
            _ => None,
        });
        let known = |id: &str| self.shop.as_ref().is_some_and(|s| self.cards(s).iter().any(|c| c.info.id == id));
        let id = create::id_from(name, &known);
        let item = create::theme_from(&self.options.appearance, worn, p.accent, id, name, author);
        let r = self.shelf.install(&item);
        let good = r.is_ok();
        self.fail_in_shop(r);
        self.count_again();
        if let Some(s) = self.shop.as_mut().filter(|_| good) {
            s.note = Some(tf("{} está em Instalados", &[&name]));
            s.window.tab(StoreTab::Mine);
        }
    }

    fn new_widget(&mut self) {
        let made = create::folder().ok_or_else(|| "Documentos".to_string()).and_then(|f| create::new_draft(&f).map_err(|e| tf("Não deu para salvar o arquivo: {}", &[&e])));
        let file = match made {
            Ok(f) => f,
            Err(e) => return self.say_in_shop(e),
        };
        let (queue, name) = (self.queue.clone(), file.clone());
        let watch = create::watch(file.clone(), move |r| queue.put(Event::Store(Arrived::Draft(name.clone(), r))));
        if let Some(s) = &mut self.shop {
            s.draft = Some(Draft { file: file.clone(), error: None, id: None, asked: None, _watch: watch });
        }
        self.in_shop_thread(move || {
            // Notepad when nothing opens this kind of file, or when what opens it can't write it.
            let mut notepad = std::process::Command::new("notepad.exe");
            notepad.arg(&file).spawn().map(|_| None).map_err(|e| e.to_string())
        });
    }

    pub(super) fn arrived(&mut self, a: Arrived) {
        match a {
            Arrived::Opened(r) => {
                self.open_shop(0);
                let Some(s) = &mut self.shop else { return };
                s.window.to_front();
                match r {
                    Err(e) => s.note = Some(e),
                    Ok((p, picture)) => {
                        if let Some(i) = picture {
                            s.pictures.insert(p.info.id.clone(), Arc::new(i));
                        }
                        s.window.tab(if matches!(p.content, Content::Theme(_)) { StoreTab::Themes } else { StoreTab::Widgets });
                        s.failed.remove(&p.info.id);
                        s.loose = Some(p);
                    }
                }
                return self.show_shop();
            }
            // Asked in a window of its own, which may close after the store.
            Arrived::Sure(StoreRequest::Remove(id)) => {
                self.remove_item(&id);
                return self.show_shop();
            }
            _ => {}
        }
        let Some(s) = &mut self.shop else { return };
        match a {
            Arrived::Catalog(c, now) => {
                if now {
                    s.net = Net::Ready;
                }
                let number = c.number;
                s.catalog = Some(c);
                if number > self.store.last_catalog {
                    self.store.last_catalog = number;
                    self.save();
                }
            }
            Arrived::NoCatalog => s.net = Net::Offline,
            Arrived::Pictures(v) => s.pictures.extend(v.into_iter().map(|(id, i)| (id, Arc::new(i)))),
            Arrived::Package(id, want, r) => self.got(id, want, r),
            Arrived::Note(n) => s.note = Some(n),
            Arrived::Draft(file, r) => {
                let Some(d) = s.draft.as_mut().filter(|d| d.file == file) else { return };
                d.error = r.as_ref().err().cloned().map(why);
                if let Ok(p) = r {
                    self.draft_is_good(p);
                }
            }
            Arrived::Sure(StoreRequest::Keep) => self.keep_in_shop(),
            Arrived::Sure(StoreRequest::Add(id, full)) => self.get(id, Want::Add(full)),
            Arrived::Sure(StoreRequest::Wallpaper) => {
                if let Some(picture) = self.trial.as_ref().and_then(|p| self.notes.picture(p)) {
                    s.wall_kept = false;
                    let r = wallpaper::everywhere(&picture).map_err(|e| e.message());
                    self.fail_in_shop(r);
                }
            }
            Arrived::DraftMay(file, id, yes) => {
                let Some(d) = s.draft.as_mut().filter(|d| d.file == file) else { return };
                // After a no, the next time it is saved asks again.
                if let Some(p) = d.asked.take_if(|p| p.info.id == id).filter(|_| yes) {
                    (d.id, d.error) = (Some(id), None);
                    self.draft_is_good(p);
                }
            }
            Arrived::Opened(_) | Arrived::Sure(_) => {}
        }
        self.show_shop();
    }

    /// On the desktop as it is now; one with an error leaves the one before in place.
    fn draft_is_good(&mut self, p: Package) {
        let id = p.info.id.clone();
        let of_others = models::get(&id).is_some() || self.shop.as_ref().and_then(|s| s.catalog.as_ref()).is_some_and(|c| c.items.iter().any(|e| e.info.id == id));
        let old = self.replaced(Some(&p)).filter(|_| !of_others);
        let next = self.shop.as_mut().and_then(|s| s.draft.as_mut()).filter(|_| !of_others).map(|d| d.next(&p, old.is_some()));
        if let (Some(Next::Ask), Some(name), Some(file)) = (&next, &old, self.shop.as_ref().and_then(|s| Some(s.draft.as_ref()?.file.clone()))) {
            let id = id.clone();
            self.ask(replaces(name), move |yes| Some(Arrived::DraftMay(file, id, yes)));
        }
        let r = if matches!(next, Some(Next::Install)) { self.shelf.install(&p) } else { Err(taken(&id)) };
        match r {
            Err(e) => _ = self.shop.as_mut().and_then(|s| s.draft.as_mut()).map(|d| d.error = Some(e)),
            Ok(()) if self.store.widgets.iter().any(|w| w.item == id) => self.show_widgets(),
            Ok(()) => {
                if !self.add_widget(&id, true) {
                    self.say_in_shop(t("Não há espaço livre na tela para mais este widget").into());
                }
            }
        }
        self.count_again();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_asks_once_before_taking_the_place_of_another() {
        let p = models::get("clock").unwrap();
        let mut d = Draft { file: PathBuf::new(), error: None, id: None, asked: None, _watch: Arc::new(()) };
        assert_eq!([d.next(&p, true), d.next(&p, true)], [Next::Ask, Next::Wait]);
        // Another id is another question.
        let other = models::get("notes").unwrap();
        assert_eq!(d.next(&other, true), Next::Ask);
        // After the yes, and also over the one the draft itself put there.
        d.id = Some("clock".into());
        assert_eq!(d.next(&p, true), Next::Install);
        assert_eq!([d.next(&other, false), d.next(&other, true)], [Next::Install, Next::Install]);
    }

    #[test]
    fn a_file_with_the_id_of_a_built_in_widget_is_refused() {
        let file = std::env::temp_dir().join(format!("doca-clock-{}.doca", std::process::id()));
        std::fs::write(&file, models::get("clock").unwrap().write().unwrap()).unwrap();
        let r = open_file(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(r.unwrap_err(), taken("clock"));
    }
}
