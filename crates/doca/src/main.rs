//! Junta as partes: um laço de mensagens, e tudo que acontece vira um `Evento` numa fila só.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod config;
mod estado;
mod icones;

use config::Config;
use doca_dock::Dock;
use doca_launchpad::Launchpad;
use doca_tipos::{AcaoDock, AcaoLaunchpad, App, Imagem, Janela, JanelaInfo, Status};
use estado::{Estado, Fazer};
use smooth_compose::Gfx;
use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Cobre o ícone ampliado da dock e o do launchpad até uma escala de 150%.
const LADO: u32 = 128;
const ACORDA: u32 = WM_APP;

enum Evento {
    Janelas(Vec<JanelaInfo>, bool),
    Status(Status),
    Apps(Vec<App>),
    Icone(String, Option<Imagem>),
    Dock(AcaoDock),
    Launchpad(AcaoLaunchpad),
    Atalho,
    TelaMudou,
    Sair,
}

/// Põe na fila e acorda o laço. Serve em qualquer thread.
#[derive(Clone)]
struct Fila {
    envia: Sender<Evento>,
    janela: Janela,
}
impl Fila {
    fn por(&self, e: Evento) {
        if self.envia.send(e).is_ok() {
            unsafe { _ = PostMessageW(Some(HWND(self.janela as _)), ACORDA, WPARAM(0), LPARAM(0)) }
        }
    }
}

thread_local! {
    static FILA: OnceCell<(Fila, u32)> = const { OnceCell::new() };
}

unsafe extern "system" fn central(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    FILA.with(|f| {
        let Some((fila, voltou)) = f.get() else { return };
        match m {
            WM_HOTKEY => fila.por(Evento::Atalho),
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => fila.por(Evento::TelaMudou),
            // A mudança de área útil, que a própria dock causa, também chega aqui e não interessa.
            WM_SETTINGCHANGE if w.0 as u32 == SPI_SETDESKWALLPAPER.0 || (l.0 != 0 && unsafe { PCWSTR(l.0 as _).as_wide() } == w!("ImmersiveColorSet").as_wide()) => fila.por(Evento::TelaMudou),
            WM_CLOSE => fila.por(Evento::Sair),
            // A sessão acaba sem voltar ao laço.
            WM_ENDSESSION if w.0 != 0 => doca_barra::restaurar(),
            _ if m == *voltou => fila.por(Evento::TelaMudou),
            _ => {}
        }
    });
    match m {
        WM_CLOSE => LRESULT(0),
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

struct Doca {
    fila: Fila,
    estado: Estado,
    dock: Dock,
    launchpad: Launchpad,
    gfx: Rc<Gfx>,
    pede_icone: Sender<App>,
    arquivo: Option<std::path::PathBuf>,
    primeira_vez: bool,
    escondendo: bool,
}

impl Doca {
    fn tratar(&mut self, eventos: Vec<Evento>) -> bool {
        let (mut dock, mut launchpad, mut tela) = (false, false, false);
        for e in eventos {
            match e {
                Evento::Janelas(js, cheia) => {
                    let titulos: Vec<_> = js.iter().map(|j| (j.id, j.titulo.clone())).collect();
                    self.estado.janelas(js);
                    self.dock.titulos(&titulos);
                    self.dock.mostrar(!cheia);
                    dock = true;
                }
                Evento::Status(s) => self.dock.status(&s),
                Evento::Apps(apps) if apps.is_empty() || apps == self.estado.instalados => {}
                Evento::Apps(apps) => {
                    self.estado.instalados = apps;
                    if std::mem::take(&mut self.primeira_vez) {
                        self.estado.fixados = config::iniciais(&self.estado.instalados);
                        self.gravar();
                    }
                    (dock, launchpad) = (true, true);
                }
                Evento::Icone(id, imagem) => {
                    self.estado.icones.insert(id, imagem.map(Arc::new));
                    (dock, launchpad) = (true, true);
                }
                Evento::Dock(a) => {
                    let fixados = self.estado.fixados.clone();
                    if !self.acao_dock(a) {
                        return false;
                    }
                    dock = true;
                    launchpad |= self.salvar_se_mudou(&fixados);
                }
                Evento::Launchpad(a) => {
                    let fixados = self.estado.fixados.clone();
                    match a {
                        AcaoLaunchpad::Abrir(id) => self.abrir(&id),
                        AcaoLaunchpad::Fixar(id) => self.estado.fixar(&id),
                        AcaoLaunchpad::Desafixar(id) => self.estado.desafixar(&id),
                        AcaoLaunchpad::Fechou => {}
                    }
                    if self.salvar_se_mudou(&fixados) {
                        (dock, launchpad) = (true, true);
                    }
                }
                Evento::Atalho => self.alternar_launchpad(),
                Evento::TelaMudou => tela = true,
                Evento::Sair => return false,
            }
        }
        if tela {
            self.gfx.recover();
            self.acomodar();
        }
        if dock {
            self.dock.itens(self.estado.dock());
        }
        for a in self.estado.faltam_icones() {
            _ = self.pede_icone.send(a);
        }
        if launchpad && self.launchpad.aberto() {
            self.launchpad.itens(&self.estado.launchpad());
        }
        true
    }

    fn acao_dock(&mut self, a: AcaoDock) -> bool {
        match a {
            AcaoDock::Clicou(id) => match self.estado.clique(&id) {
                Fazer::Abrir(_) => self.abrir(&id),
                Fazer::Ativar(j) => doca_janelas::ativar(j),
                Fazer::Minimizar(j) => doca_janelas::minimizar(j),
                Fazer::Nada => {}
            },
            AcaoDock::NovaJanela(id) => self.abrir(&id),
            AcaoDock::IrPara(j) => doca_janelas::ativar(j),
            AcaoDock::FecharJanelas(id) => self.estado.janelas_de(&id).into_iter().for_each(doca_janelas::fechar),
            AcaoDock::Fixar(id) => self.estado.fixar(&id),
            AcaoDock::Desafixar(id) => self.estado.desafixar(&id),
            AcaoDock::Reordenou(ids) => self.estado.reordenar(&ids),
            AcaoDock::AbrirLaunchpad => self.alternar_launchpad(),
            AcaoDock::AbrirRede => endereco("ms-availablenetworks:"),
            AcaoDock::AbrirSom => endereco("ms-settings:sound"),
            AcaoDock::AbrirBateria => endereco("ms-settings:powersleep"),
            AcaoDock::AbrirCalendario => endereco("ms-actioncenter:"),
            // Com o som parado o Windows leva até um terço de segundo para acordá-lo.
            AcaoDock::MudarVolume(v) => _ = std::thread::spawn(move || doca_status::definir_volume(v)),
            AcaoDock::AlternarMudo => _ = std::thread::spawn(doca_status::alternar_mudo),
            AcaoDock::Sair => return false,
        }
        true
    }

    fn abrir(&self, id: &str) {
        let Some(app) = self.estado.app(id) else { return };
        self.dock.abrindo(id);
        // Fora daqui porque um programa lento para abrir seguraria a dock.
        std::thread::spawn(move || avisar_erro(doca_apps::abrir(&app)));
    }

    fn alternar_launchpad(&mut self) {
        if self.launchpad.aberto() {
            return self.launchpad.fechar();
        }
        self.launchpad.itens(&self.estado.launchpad());
        self.launchpad.abrir();
        self.listar_apps();
    }

    fn listar_apps(&self) {
        let fila = self.fila.clone();
        std::thread::spawn(move || fila.por(Evento::Apps(doca_apps::listar())));
    }

    /// Lugar e medidas, depois de criar ou de a tela mudar.
    fn acomodar(&self) {
        self.dock.folga(if self.escondendo { 0 } else { barra_real() });
        self.dock.refazer();
        self.launchpad.refazer();
        if self.escondendo {
            // De novo: o Explorer cria barras visíveis quando reinicia ou ganha um monitor.
            avisar_erro(doca_barra::esconder());
            doca_barra::reservar(self.dock.janela(), self.dock.altura());
        }
    }

    fn salvar_se_mudou(&self, antes: &[App]) -> bool {
        let mudou = antes != self.estado.fixados;
        if mudou {
            self.gravar();
        }
        mudou
    }
    fn gravar(&self) {
        if let Some(a) = &self.arquivo {
            avisar_erro(config::gravar(a, &Config { fixados: self.estado.fixados.clone() }).map_err(|e| e.to_string()));
        }
    }
}

fn avisar_erro(r: std::result::Result<(), String>) {
    if let Err(e) = r {
        eprintln!("doca: {e}");
    }
}
fn endereco(uri: &'static str) {
    std::thread::spawn(move || avisar_erro(doca_apps::abrir_endereco(uri)));
}

/// Quanto a barra do Windows ocupa embaixo do monitor principal.
fn barra_real() -> i32 {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if !GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m).as_bool() {
            return 0;
        }
    }
    m.rcMonitor.bottom - m.rcWork.bottom
}

fn criar_central() -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let classe = WNDCLASSW { lpfnWndProc: Some(central), hInstance: inst.into(), lpszClassName: w!("DocaCentral"), ..Default::default() };
        RegisterClassW(&classe);
        // De topo e escondida, não de mensagens: só assim recebe os avisos gerais do sistema.
        CreateWindowExW(WS_EX_TOOLWINDOW, w!("DocaCentral"), w!("Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
    }
}

fn rodar(esconder: bool, segundos: Option<u32>) -> Result<()> {
    unsafe {
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _unica = CreateMutexW(None, false, w!("Local\\DocaUnica"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        // Sobrou de uma vez em que nem o guarda conseguiu devolver.
        doca_barra::restaurar();

        let _despachante = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let hwnd = criar_central()?;
        let (envia, recebe) = channel();
        let fila = Fila { envia, janela: hwnd.0 as Janela };
        FILA.with(|f| _ = f.set((fila.clone(), RegisterWindowMessageW(w!("TaskbarCreated")))));

        let gfx = Gfx::new()?;
        let (f, g) = (fila.clone(), fila.clone());
        let dock = Dock::nova(&gfx, Rc::new(move |a| f.por(Evento::Dock(a))))?;
        let launchpad = Launchpad::novo(&gfx, Rc::new(move |a| g.por(Evento::Launchpad(a))))?;

        let (pede_icone, pedidos) = channel::<App>();
        let f = fila.clone();
        let arquivo = config::caminho();
        let pasta = arquivo.as_ref().map_or_else(|| std::env::temp_dir().join("Doca"), |a| a.with_file_name("icones"));
        std::thread::spawn(move || pedidos.iter().for_each(|a| f.por(Evento::Icone(a.id.clone(), icones::obter(&pasta, &a, LADO, doca_apps::icone)))));

        let lida = arquivo.as_deref().and_then(config::ler);
        let primeira_vez = lida.is_none();
        let mut estado = Estado::default();
        estado.fixados = lida.unwrap_or_default().fixados;
        let mut doca = Doca {
            primeira_vez,
            estado,
            fila: fila.clone(),
            dock,
            launchpad,
            gfx,
            pede_icone,
            arquivo,
            escondendo: false,
        };
        if esconder {
            // Sem guarda não se esconde nada.
            match doca_barra::iniciar_guarda().and_then(|()| doca_barra::esconder()) {
                Ok(()) => doca.escondendo = true,
                Err(e) => {
                    eprintln!("doca: {e}");
                    doca_barra::restaurar();
                }
            }
        }
        doca.acomodar();
        doca.dock.status(&doca_status::ler());
        doca.tratar(vec![Evento::Janelas(doca_janelas::listar(), doca_janelas::tela_cheia())]);
        doca.listar_apps();

        let f = fila.clone();
        let _janelas = doca_janelas::vigiar(move || f.por(Evento::Janelas(doca_janelas::listar(), doca_janelas::tela_cheia())));
        let f = fila.clone();
        let _status = doca_status::vigiar(move |s| f.por(Evento::Status(s)));
        // O primeiro costuma ser do aplicativo do Claude; vale o que estiver livre.
        let livre = [MOD_CONTROL | MOD_ALT, MOD_WIN | MOD_ALT].iter().any(|m| RegisterHotKey(Some(hwnd), 1, *m | MOD_NOREPEAT, VK_SPACE.0 as u32).is_ok());
        if !livre {
            eprintln!("doca: Ctrl+Alt+Espaço e Win+Alt+Espaço já são de outros programas");
        }
        if let Some(s) = segundos {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(s as u64));
                fila.por(Evento::Sair);
            });
        }

        laco(&mut doca, &recebe);

        doca.dock.mostrar(false);
        doca_barra::liberar(doca.dock.janela());
        doca_barra::restaurar();
        Ok(())
    }
}

/// A fila é esvaziada depois de cada mensagem, e não ao tratar a que acorda: um menu aberto tem o
/// próprio laço, que a consumiria.
fn laco(doca: &mut Doca, recebe: &Receiver<Evento>) {
    let mut m = MSG::default();
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            let eventos: Vec<_> = recebe.try_iter().collect();
            if !eventos.is_empty() && !doca.tratar(eventos) {
                return;
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let depois = |nome: &str| args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1)?.parse::<u32>().ok());
    if args.iter().any(|a| a == "--guarda") {
        return depois("--guarda").map_or_else(doca_barra::restaurar, doca_barra::guardar);
    }
    if args.iter().any(|a| a == "--restaurar") {
        return doca_barra::restaurar();
    }
    if let Err(e) = rodar(args.iter().any(|a| a == "--esconder"), depois("--segundos")) {
        doca_barra::restaurar();
        eprintln!("doca: {e}");
        let texto = HSTRING::from(format!("A Doca não conseguiu iniciar.\n{e}"));
        unsafe { MessageBoxW(None, &texto, w!("Doca"), MB_ICONERROR) };
    }
}
