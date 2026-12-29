//! O que as partes trocam entre si. Sem nada de Windows aqui.
mod space;
mod text_edit;

use serde::{Deserialize, Serialize};
pub use space::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
pub use text_edit::TextEdit;

/// Um HWND. Número simples para poder atravessar threads.
pub type Window = isize;

/// Pixels BGRA com alfa pré-multiplicado, linha a linha, sem sobra.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// O nome de um arquivo em até `maximum` letras, sem esconder o que ele é: corta no meio, porque a extensão fica no
/// fim, e troca os caracteres invisíveis que inverteriam a ordem das letras.
pub fn file_label(name: &str, maximum: usize) -> String {
    let stranger = |c: char| c.is_control() || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let v: Vec<char> = name.chars().map(|c| if stranger(c) { '\u{fffd}' } else { c }).collect();
    if v.len() <= maximum {
        return v.into_iter().collect();
    }
    let extension = v.iter().rev().position(|c| *c == '.').map_or(0, |n| n + 1);
    let end = (maximum / 3).max(8).max(extension).min(maximum.saturating_sub(1));
    v[..maximum.saturating_sub(end + 1)].iter().chain(&['…']).chain(&v[v.len() - end..]).collect()
}

/// Um programa do menu Iniciar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    /// O nome de análise dentro de `shell:AppsFolder`: o AUMID, ou o que o Windows usa no lugar dele.
    /// Para um programa aberto que não está no menu, o caminho do executável.
    pub id: String,
    #[serde(rename = "nome")]
    pub name: String,
    /// O executável, quando se sabe qual é.
    pub exe: Option<PathBuf>,
}

/// O que distingue uma pasta posta na dock de um programa, no começo do `id`.
pub const FOLDER: &str = "pasta:";
/// O mesmo para uma pasta do launchpad, que abre todos os apps dela.
pub const GROUP: &str = "grupo:";
/// O `id` da Lixeira na dock: o nome de análise dela no shell.
pub const TRASH: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

impl App {
    /// Uma pasta como ícone da dock.
    pub fn for_folder(path: &Path) -> App {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        App { id: format!("{FOLDER}{}", path.display()), name, exe: None }
    }
    pub fn folder(&self) -> Option<&Path> {
        self.id.strip_prefix(FOLDER).map(Path::new)
    }
    /// A pasta do launchpad com este nome como ícone da dock.
    pub fn for_group(name: &str) -> App {
        App { id: format!("{GROUP}{name}"), name: name.into(), exe: None }
    }
    pub fn group(&self) -> Option<&str> {
        self.id.strip_prefix(GROUP)
    }
    pub fn trash(&self) -> bool {
        self.id == TRASH
    }
    /// Vem com o Windows, como o Explorador: não há o que desinstalar.
    pub fn of_windows_ui(&self) -> bool {
        let folder = std::env::var_os("windir").map(|p| p.to_string_lossy().to_lowercase() + "\\");
        self.exe.as_ref().zip(folder).is_some_and(|(e, p)| e.to_string_lossy().to_lowercase().starts_with(&p))
    }
}

/// Uma janela que mereceria um botão na barra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: Window,
    pub title: String,
    pub exe: Option<PathBuf>,
    /// Só quando a janela ou o pacote dela declara um.
    pub aumid: Option<String>,
    pub minimized: bool,
    pub active: bool,
}

/// Uma janela aberta, para o Alt+Tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub window: Window,
    pub title: String,
    pub minimized: bool,
    pub app: App,
    pub icon: Option<Arc<Image>>,
}

/// Um ícone da dock.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemDock {
    pub app: App,
    pub pinned: bool,
    pub windows: Vec<Window>,
    pub is_active: bool,
    pub icon: Option<Arc<Image>>,
    pub mark: Mark,
}

/// O que um programa põe por cima do próprio ícone na barra.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mark {
    /// Quantas coisas não lidas, quando dá para saber.
    pub countdown: Option<u32>,
    /// A figura pequena que o programa mandou.
    pub badge: Option<Arc<Image>>,
    pub progress: Option<Progress>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// Andando sem dizer quanto falta.
    Lacking,
    /// De 0 a 1.
    Normal(f32),
    Paused(f32),
    Fault(f32),
}

/// Um arquivo, pasta ou página que um app abriu há pouco, ou algo dentro de uma pasta.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub name: String,
    /// O nome de análise no shell: um caminho, quase sempre.
    pub target: String,
}

/// Aplicativos juntos num ícone só do launchpad.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchpadFolder {
    #[serde(rename = "nome")]
    pub name: String,
    /// Os `id` dos apps, na ordem.
    pub apps: Vec<String>,
}

/// Um ícone do launchpad.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemLaunchpad {
    pub app: App,
    pub pinned: bool,
    pub icon: Option<Arc<Image>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Network {
    #[default]
    Absent,
    Cable,
    /// Barras de sinal, de 0 a 4.
    Wifi(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    /// De 0 a 1.
    pub charge: f32,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// De 0 a 1.
    pub level: f32,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Status {
    /// No formato do usuário, por exemplo "14:32".
    pub hour: String,
    /// Curta, por exemplo "sex., 25 de dez.".
    pub date: String,
    pub network: Network,
    pub battery: Option<Battery>,
    pub volume: Option<Volume>,
    pub usage: Usage,
    /// Só com mais de um instalado.
    pub keyboard: Option<Keyboard>,
    /// Quem está ouvindo agora; `None` se ninguém.
    pub mic: Option<Mic>,
    /// Quem está com a câmera aberta.
    pub camera: Vec<Who>,
}

/// Os teclados instalados e o que está em uso na janela da frente.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Keyboard {
    pub current: usize,
    pub everything: Vec<Script>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Script {
    /// O número que o Windows dá a ela.
    pub id: isize,
    /// O que cabe na barra, como "PT".
    pub abbreviation: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mic {
    pub who: Vec<Who>,
    /// Todos os microfones ligados estão calados.
    pub muted: bool,
}

/// Um programa que usa algo do computador: o executável ou o pacote da Loja, e como chamá-lo.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Who {
    pub id: String,
    pub name: String,
}

/// Quanto um programa está pesando, somados os processos dele.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Load {
    /// O caminho do executável.
    pub id: String,
    pub name: String,
    pub icon: Option<Arc<Image>>,
    /// De 0 a 1, do computador inteiro.
    pub processor: f32,
    /// Em bytes.
    pub memory: u64,
    /// No modo de eficiência, a pedido da pessoa.
    pub is_calm: bool,
    /// Faz parte do Windows: não se acalma nem se fecha daqui.
    pub of_windows_ui: bool,
}

/// Algo que o próprio programa oferece no menu dele, como "Nova janela anônima".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub name: String,
    pub program: PathBuf,
    pub arguments: String,
    pub folder: String,
}

/// O que o menu de um app oferece além das ações da Doca.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct OfApp {
    pub recents: Vec<Recent>,
    pub tasks: Vec<Task>,
}

/// De 0 a 1, arredondado para não avisar a cada tremida.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Usage {
    pub processor: f32,
    pub memory: f32,
}

/// O que a pessoa escolhe na janela de configurações.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Esconde a barra do Windows e fica no lugar dela.
    #[serde(rename = "no_lugar_da_barra")]
    pub replace_taskbar: bool,
    /// O que cada barra faz longe do ponteiro.
    #[serde(rename = "icones")]
    pub icons: Collapse,
    #[serde(rename = "relogio")]
    pub clock: Collapse,
    /// As janelas usam a tela toda e a dock fica por cima, em vez de parar acima dela.
    #[serde(rename = "janelas_por_baixo")]
    pub windows_underneath: bool,
    /// Em por cento, dentro de `SIZES`.
    #[serde(rename = "tamanho")]
    pub size: u8,
    /// Em pé, os pontos abaixo são contados ao longo do lado e para longe dele.
    #[serde(rename = "lado")]
    pub side: Side,
    /// O ponto da tela em que a dock fica: de -2, na esquerda, a 2, com 0 no meio.
    #[serde(rename = "coluna")]
    pub column: i8,
    /// E de 0, embaixo, a 4, no alto.
    #[serde(rename = "linha")]
    pub row: u8,
    /// O mesmo para a barra do relógio. Na mesma linha dos ícones ela fica sempre numa ponta.
    #[serde(rename = "relogio_coluna")]
    pub clock_column: i8,
    #[serde(rename = "relogio_linha")]
    pub clock_row: u8,
    /// As duas barras viraram uma só, que anda e se recolhe com a dos ícones.
    #[serde(rename = "juncao")]
    pub joint: Joint,
    /// O lugar das barras na outra orientação, deitada ou em pé.
    #[serde(rename = "outro")]
    pub other: Placement,
    /// A tecla Windows abre o launchpad.
    #[serde(rename = "tecla_windows")]
    pub windows_key: bool,
    /// O Alt+Tab daqui no lugar do que é do Windows.
    pub alt_tab: bool,
    #[serde(rename = "iniciar_com_windows")]
    pub start_with_windows: bool,
    #[serde(rename = "guardar_copiados")]
    pub keep_clips: bool,
    /// A miniatura de cada captura de tela, por uns segundos junto da dock.
    #[serde(rename = "mostrar_captura")]
    pub show_capture: bool,
    /// Perguntar ao GitHub, ao abrir e uma vez por dia, se há versão nova. Instalar é sempre a pessoa que manda.
    #[serde(rename = "procurar_atualizacao")]
    pub check_update: bool,
    #[serde(rename = "idioma")]
    pub language: Language,
    #[serde(rename = "aparencia")]
    pub appearance: Appearance,
}

/// Em que língua a Doca fala.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    /// A do Windows.
    #[default]
    Windows,
    #[serde(rename = "Portugues")]
    Portuguese,
    #[serde(rename = "Ingles")]
    English,
    #[serde(rename = "Espanhol")]
    Spanish,
    #[serde(rename = "Frances")]
    French,
    #[serde(rename = "Alemao")]
    German,
    #[serde(rename = "Japones")]
    Japanese,
    #[serde(rename = "Chines")]
    Chinese,
    #[serde(rename = "Coreano")]
    Korean,
}

/// A borda da tela em que a dock vive; nos lados, ela fica em pé.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    #[serde(rename = "Embaixo")]
    Bottom,
    #[serde(rename = "Cima")]
    Top,
    #[serde(rename = "Esquerda")]
    Left,
    #[serde(rename = "Direita")]
    Right,
}

impl Side {
    pub fn upright(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
    pub fn opposite(self) -> Side {
        match self {
            Side::Bottom => Side::Top,
            Side::Top => Side::Bottom,
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// Onde estão as duas barras.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    #[serde(rename = "lado")]
    pub side: Side,
    #[serde(rename = "coluna")]
    pub column: i8,
    #[serde(rename = "linha")]
    pub row: u8,
    #[serde(rename = "relogio_coluna")]
    pub clock_column: i8,
    #[serde(rename = "relogio_linha")]
    pub clock_row: u8,
    #[serde(rename = "juncao")]
    pub joint: Joint,
}

impl Default for Placement {
    /// O da orientação que ainda não foi usada: em pé, à esquerda.
    fn default() -> Self {
        Placement { side: Side::Left, column: 0, row: 0, clock_column: 2, clock_row: 0, joint: Joint::Absent }
    }
}

impl Options {
    /// O que a barra dos ícones, ou a do relógio, faz longe do ponteiro. Juntas, uma não tem como sair da tela sem
    /// a outra: a que se esconderia fica recolhida.
    pub fn mode(&self, clock: bool) -> Collapse {
        let (hers, another) = if clock { (self.clock, self.icons) } else { (self.icons, self.clock) };
        if self.joint != Joint::Absent && hers == Collapse::Hide && another != Collapse::Hide {
            Collapse::One
        } else {
            hers
        }
    }
    pub fn placement(&self) -> Placement {
        Placement { side: self.side, column: self.column, row: self.row, clock_column: self.clock_column, clock_row: self.clock_row, joint: self.joint }
    }
    fn by_place(&mut self, l: Placement) {
        (self.side, self.column, self.row, self.clock_column, self.clock_row, self.joint) = (l.side, l.column, l.row, l.clock_column, l.clock_row, l.joint);
    }
    /// Deita a dock ou a põe em pé. Cada orientação lembra o lugar das suas barras.
    pub fn orient(&mut self, upright: bool) {
        if self.side.upright() != upright {
            self.touch_edge();
            let from_here = self.placement();
            let fresh = std::mem::replace(&mut self.other, from_here);
            self.by_place(fresh);
            self.touch_edge();
        }
    }
    /// Passando do meio, os ícones são da borda oposta: assim eles encostam nela e crescem para dentro da tela. O
    /// que se vê fica onde está.
    pub fn touch_edge(&mut self) {
        // Antes da 0.9.0 o lado da outra orientação não era guardado.
        if self.other.side.upright() == self.side.upright() {
            self.other.side = if self.side.upright() { Side::Bottom } else { Side::Left };
        }
        if self.row > 2 {
            (self.side, self.row, self.clock_row) = (self.side.opposite(), 4 - self.row.min(4), 4 - self.clock_row.min(4));
            self.joint = match self.joint {
                Joint::Above => Joint::Below,
                Joint::Below => Joint::Above,
                j => j,
            };
        }
    }
}

/// De que lado dos ícones o relógio está grudado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Joint {
    #[serde(rename = "Nenhuma")]
    Absent,
    #[serde(rename = "Acima")]
    Above,
    #[serde(rename = "Abaixo")]
    Below,
    #[serde(rename = "Esquerda")]
    Left,
    #[serde(rename = "Direita")]
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Collapse {
    #[serde(rename = "Nunca")]
    Never,
    /// Fica só o primeiro ícone, ou só a hora.
    #[serde(rename = "Um")]
    One,
    /// Sai da tela e volta pela borda.
    #[serde(rename = "Esconder")]
    Hide,
}

/// O jeito do vidro da dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    #[serde(rename = "tema")]
    pub theme: Theme,
    #[serde(rename = "vidro")]
    pub pane: Pane,
    #[serde(rename = "cor")]
    pub color: ColorChoice,
    #[serde(rename = "cantos")]
    pub corners: Corners,
    pub zoom: Zoom,
    /// Quanto o ícone sob o ponteiro cresce, em por cento, até 90.
    #[serde(rename = "lupa")]
    pub magnifier: u8,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance { theme: Theme::Automatic, pane: Pane::Normal, color: ColorChoice::Absent, corners: Corners::Regular, zoom: Zoom::Wave, magnifier: 60 }
    }
}

/// Quem cresce com o ponteiro na dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Zoom {
    /// O ícone apontado e, cada vez menos, os do lado.
    #[serde(rename = "Onda")]
    Wave,
    /// Só o apontado, sem mexer nos outros.
    #[serde(rename = "Icone")]
    Icon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    /// O do Windows.
    #[serde(rename = "Automatico")]
    Automatic,
    #[serde(rename = "Claro")]
    Light,
    #[serde(rename = "Escuro")]
    IsDark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pane {
    #[serde(rename = "Transparente")]
    Transparent,
    Normal,
    #[serde(rename = "Fosco")]
    Frosted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorChoice {
    #[serde(rename = "Nenhuma")]
    Absent,
    #[serde(rename = "Capa")]
    Cover,
    #[serde(rename = "Azul")]
    Blue,
    #[serde(rename = "Roxo")]
    Purple,
    #[serde(rename = "Rosa")]
    Pink,
    #[serde(rename = "Vermelho")]
    Red,
    #[serde(rename = "Laranja")]
    Orange,
    #[serde(rename = "Verde")]
    Green,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corners {
    #[serde(rename = "Retos")]
    Square,
    #[serde(rename = "Normais")]
    Regular,
    #[serde(rename = "Redondos")]
    Rounded,
}

/// O timer ao lado do relógio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timer {
    /// Em segundos.
    pub left_over: u32,
    pub total: u32,
    pub paused: bool,
    /// Fica à mostra até a pessoa ver.
    pub ended: bool,
    /// O intervalo entre dois pomodoros.
    pub rest_time: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerRequest {
    /// Em segundos.
    Begin(u32),
    /// 25 minutos de trabalho e 5 de descanso, até parar.
    Pomodoro,
    PauseResume,
    Stop,
}

/// Onde pôr uma janela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    Left,
    Right,
    Maximized,
    OtherMonitor,
}

/// O menor e o maior tamanho da dock. O maior de verdade ainda depende de quantos ícones cabem na tela.
pub const SIZES: std::ops::RangeInclusive<u8> = 70..=130;

impl Default for Options {
    fn default() -> Self {
        Options {
            replace_taskbar: true,
            icons: Collapse::Never,
            clock: Collapse::Never,
            windows_underneath: true,
            size: 100,
            side: Side::Bottom,
            column: 0,
            row: 0,
            clock_column: 2,
            clock_row: 0,
            joint: Joint::Absent,
            other: Placement::default(),
            windows_key: true,
            alt_tab: true,
            start_with_windows: true,
            keep_clips: true,
            show_capture: true,
            check_update: true,
            language: Language::Windows,
            appearance: Appearance::default(),
        }
    }
}

/// Uma saída ou entrada de som.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub active: bool,
}

/// O volume de um programa que está usando o som.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgramSound {
    pub id: String,
    pub name: String,
    pub icon: Option<Arc<Image>>,
    pub level: f32,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Music {
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Image>>,
    pub playing: bool,
    /// Em segundos, no instante do aviso.
    pub position: f32,
    /// Zero quando o programa não diz.
    pub duration: f32,
    pub can_go_back: bool,
    pub can_advance: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ControlState {
    pub outputs: Vec<Output>,
    pub inputs: Vec<Output>,
    pub programs: Vec<ProgramSound>,
    pub volume: Option<Volume>,
    pub mic: Option<Volume>,
    /// De 0 a 1; `None` se nenhuma tela deixa mudar.
    pub brightness: Option<f32>,
    pub music: Option<Music>,
    /// `None` sem a placa, ou antes da primeira leitura.
    pub wifi: Option<Wifi>,
    pub bluetooth: Option<Bluetooth>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wifi {
    pub enabled: bool,
    pub connecting: bool,
    /// A rede em uso.
    pub network: Option<String>,
    /// `None`: o Windows não deixa ver sem a permissão de local.
    pub networks: Option<Vec<WifiNetwork>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WifiNetwork {
    pub name: String,
    /// O nome com que o Windows a guardou, se já entrou nela.
    pub profile: Option<String>,
    /// De 0 a 4.
    pub signal: u8,
    pub is_connected: bool,
    pub holds_on: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bluetooth {
    pub enabled: bool,
    /// Só os pareados.
    pub devices: Vec<Device>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub connected: bool,
    /// Fones e caixas: os que o Windows deixa conectar e desconectar daqui.
    pub is_audio: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControlCommand {
    Volume(f32),
    ToggleMute,
    UseOutput(String),
    Mic(f32),
    ToggleMicMute,
    /// Todos de uma vez, seja qual for o que um programa escolheu.
    SilenceMics(bool),
    UseInput(String),
    ProgramVolume(String, f32),
    ProgramMuted(String),
    Brightness(f32),
    PlayPause,
    Previous,
    NextOne,
    /// Em segundos.
    SwitchTo(f32),
    TurnOnWifi(bool),
    /// O perfil de uma rede conhecida.
    ConnectWifi(String),
    DisconnectWifi,
    TurnOnBluetooth(bool),
    /// O id do aparelho, e se é para conectar ou desconectar.
    ConnectBluetooth(String, bool),
}

/// Um ícone de programa em segundo plano, dos que ficam perto do relógio.
#[derive(Clone, Debug, PartialEq)]
pub struct TrayIcon {
    pub id: String,
    pub hint: String,
    pub icon: Option<Arc<Image>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    LeftButton,
    Double,
    RightButton,
}

/// Uma notificação do Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u32,
    /// O AUMID de quem avisou, para abrir ao clicar.
    pub app: String,
    pub name: String,
    pub title: String,
    pub text: String,
    /// "14:32", ou a data curta se não foi hoje.
    pub hour: String,
}

/// Um resultado da busca que não é um aplicativo.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: String,
    pub title: String,
    /// O caminho do arquivo, a conta digitada ou onde fica nas Configurações.
    pub detail: String,
    pub kind: HitKind,
    pub icon: Option<Arc<Image>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitKind {
    Calc,
    Timer,
    SettingPage,
    File,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DockAction {
    /// Clique normal no ícone de um app (id do app).
    Clicked(String),
    /// Clique do meio, ou "Nova janela" no menu.
    NewWindow(String),
    /// Escolhida pelo título no menu do app.
    SwitchTo(Window),
    CloseWindows(String),
    PinApp(String),
    Unpin(String),
    AsAdmin(String),
    ShowFolder(String),
    Uninstall(String),
    /// Encerra o app sem esperar por ele.
    ForceClose(String),
    OpenRecent(String, Recent),
    /// Uma das tarefas que o app põe no próprio menu.
    OpenTask(Task),
    /// Solta a janela neste ponto da tela, em pixels físicos: numa ponta ela se encaixa.
    CarryWindow(Window, i32, i32),
    /// Mostra a janela ao vivo, pequena, por cima de tudo.
    FloatWindow(Window),
    StopFloating(Window),
    /// Passa a janela da frente para o teclado com este número.
    UseKeyboard(isize),
    /// Cala ou devolve todos os microfones ligados.
    SilenceMic(bool),
    Loads(LoadRequest),
    /// Arquivos soltos num ícone.
    Released(String, Vec<PathBuf>),
    /// Uma pasta solta na ilha, fora dos ícones.
    PinFolder(PathBuf),
    /// Põe ou tira a Lixeira e os Downloads.
    ToggleTrash,
    ToggleDownloads,
    EmptyTrash,
    /// Minimiza tudo, ou devolve o que estava aberto.
    ShowDesktop,
    SnapWindow(Window, Snap),
    Timer(TimerRequest),
    Space(SpaceRequest),
    Music(ControlCommand),
    /// A nova ordem dos fixados, depois de arrastar.
    Reordered(Vec<String>),
    OpenLaunchpad,
    /// Clique na rede: o painel, já com a lista do Wi-Fi.
    OpenNetwork,
    /// Clique na capa da música ou na bateria.
    OpenPanel,
    /// Clique no relógio.
    OpenNotices,
    OpenClips,
    /// Abre o Gerenciador de Tarefas.
    OpenTaskManager,
    /// Um endereço `ms-settings:` fixo no código.
    OpenSetting(&'static str),
    PowerAction(PowerAction),
    /// O X na prévia de uma janela.
    CloseOneWindow(Window),
    /// Uma opção mudou; vem o conjunto inteiro, já com a mudança.
    Options(Options),
    ChangeVolume(f32),
    /// A roda no ícone de um programa, em passos: só o som dele.
    AppVolume(String, f32),
    ToggleMute,
    CheckUpdate,
    /// Baixar e instalar a que foi achada.
    Refresh,
    OpenPage(Page),
    /// "Sair da Doca", no menu do fundo.
    Quit,
}

/// O cartão de quem está pesando.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadRequest {
    /// Passa a querer a lista, de tempos em tempos.
    DidOpen,
    DidClose,
    /// Põe ou tira o programa do modo de eficiência.
    CalmDown(String, bool),
    Close(String),
}

/// O que se sabe de uma versão mais nova.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Update {
    #[default]
    NotChecked,
    Checking,
    UpToDate,
    /// O número dela.
    HasSome(String),
    Installing,
    /// O que dizer à pessoa.
    Failed(String),
}

/// As únicas páginas da internet que a Doca abre, no navegador da pessoa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Project,
    License,
    WhatsNew,
}

impl Page {
    pub fn address(self) -> &'static str {
        match self {
            Page::Project => "https://github.com/caionunespn/doca",
            Page::License => "https://github.com/caionunespn/doca/blob/main/LICENSE",
            Page::WhatsNew => "https://github.com/caionunespn/doca/releases/latest",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    LockScreen,
    Suspend,
    Restart,
    TurnOff,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LaunchpadAction {
    Open(String),
    PinApp(String),
    Unpin(String),
    AsAdmin(String),
    ShowFolder(String),
    Uninstall(String),
    /// O texto mudou; os achados dele voltam por `hits`. Vazio quando a busca foi limpa.
    Search(String),
    /// Abrir o arquivo ou a configuração; numa conta, copiar o resultado.
    OpenHit(Hit),
    /// Pôr na dock a pasta com este nome.
    PinGroup(String),
    /// As pastas mudaram; vem o conjunto inteiro.
    Folders(Vec<LaunchpadFolder>),
    /// Já começou a fechar, por Esc, clique fora ou perda de foco.
    DidClose,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    ControlCommand(ControlCommand),
    /// Com o ponto da tela, em pixels físicos, onde o menu do programa deve aparecer.
    Tray(String, Button, i32, i32),
    OpenNotice(Notice),
    RemoveNotice(u32),
    ClearNotices,
    /// Um endereço `ms-settings:` fixo no código.
    OpenSetting(&'static str),
    DidClose,
}

/// Lê um tempo livre (em segundos, de 1 s a 24 h): `15`, `2,5`, `90s`, `1h30`, `1:30`, `1:05:00`.
pub fn read_time(text: &str) -> Option<u32> {
    const MAXIMUM: f64 = 24.0 * 3600.0;
    let s = text.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    if s.contains(':') {
        let pieces: Vec<u32> = s.split(':').map(|p| (!p.is_empty()).then(|| p.parse().ok()).flatten()).collect::<Option<_>>()?;
        let seg = match pieces.as_slice() {
            [m, s] => m.checked_mul(60)?.checked_add(*s)?,
            [h, m, s] if *m < 60 && *s < 60 => h.checked_mul(3600)?.checked_add(m * 60)?.checked_add(*s)?,
            _ => return None,
        };
        return (1..=MAXIMUM as u32).contains(&seg).then_some(seg);
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut total = 0.0f64;
    let mut pieces = 0u32;
    let mut last_one: Option<char> = None;
    let mut explicit = false;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start_id = i;
        let mut point = false;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || (!point && matches!(bytes[i], b'.' | b','))) {
            point |= matches!(bytes[i], b'.' | b',');
            i += 1;
        }
        if i == start_id {
            return None;
        }
        let num: f64 = s[start_id..i].replace(',', ".").parse().ok()?;
        if !num.is_finite() || num < 0.0 {
            return None;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let u_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'0'..=b'9' | b'.' | b',') {
            i += 1;
        }
        let u = &s[u_start..i];
        // Abreviada, como em "2 Std. 5 Min.".
        if !u.is_empty() && bytes.get(i) == Some(&b'.') {
            i += 1;
        }
        let (factor, next_y) = match u {
            "h" | "hr" | "hrs" | "hora" | "horas" | "hour" | "hours" | "heure" | "heures" | "std" | "stunde" | "stunden" | "時間" | "小时" | "小時" | "시간" => {
                explicit = true;
                (3600.0, 'h')
            }
            "m" | "min" | "mins" | "minuto" | "minutos" | "minute" | "minutes" | "minuten" | "分" | "分钟" | "分鐘" | "분" => {
                explicit = true;
                (60.0, 'm')
            }
            "s" | "seg" | "segs" | "segundo" | "segundos" | "sec" | "secs" | "second" | "seconds" | "seconde" | "secondes" | "sek" | "sekunde" | "sekunden" | "秒" | "초" => {
                explicit = true;
                (1.0, 's')
            }
            "" => match last_one {
                None => (60.0, 'm'),
                Some('h') if explicit => (60.0, 'm'),
                Some('m') if explicit => (1.0, 's'),
                _ => return None,
            },
            _ => return None,
        };
        total += num * factor;
        last_one = Some(next_y);
        pieces += 1;
    }
    if pieces == 0 || !total.is_finite() {
        return None;
    }
    let seg = total.round();
    (1.0..=MAXIMUM).contains(&seg).then_some(seg as u32)
}

pub fn format_time(seconds: u32) -> String {
    match seconds / 3600 {
        0 => format!("{}:{:02}", seconds / 60, seconds % 60),
        h => format!("{h}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
    }
}

/// Junta fixados e janelas abertas nos ícones da dock: primeiro os fixados, na ordem deles, depois
/// os abertos, na ordem em que apareceram.
pub fn group_up(pinned_apps: &[App], installed: &[App], windows: &[WindowInfo]) -> Vec<ItemDock> {
    let mut items: Vec<ItemDock> = pinned_apps.iter().map(|a| ItemDock { app: a.clone(), pinned: true, windows: vec![], is_active: false, icon: None, mark: Mark::default() }).collect();
    for j in windows {
        let i = match items.iter().position(|i| belongs(j, &i.app)) {
            Some(i) => i,
            None => {
                let app = installed.iter().find(|a| belongs(j, a)).cloned().or_else(|| {
                    let exe = j.exe.clone()?;
                    let name = exe.file_stem().map(|n| n.to_string_lossy().into_owned())?;
                    Some(App { id: exe.to_string_lossy().into_owned(), name, exe: Some(exe) })
                });
                let Some(app) = app else { continue };
                items.push(ItemDock { app, pinned: false, windows: vec![], is_active: false, icon: None, mark: Mark::default() });
                items.len() - 1
            }
        };
        items[i].windows.push(j.id);
        items[i].is_active |= j.active;
    }
    items
}

fn belongs(j: &WindowInfo, a: &App) -> bool {
    if let Some(id) = &j.aumid {
        if id.eq_ignore_ascii_case(&a.id) {
            return true;
        }
    }
    match (&j.exe, &a.exe) {
        (Some(x), Some(y)) => x.as_os_str().eq_ignore_ascii_case(y.as_os_str()),
        (Some(x), None) => x.as_os_str().eq_ignore_ascii_case(&a.id),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(id: &str, exe: &str) -> App {
        App { id: id.into(), name: id.into(), exe: (!exe.is_empty()).then(|| exe.into()) }
    }
    fn win_of(id: Window, exe: &str, aumid: Option<&str>, active: bool) -> WindowInfo {
        WindowInfo { id, title: String::new(), exe: Some(exe.into()), aumid: aumid.map(Into::into), minimized: false, active }
    }
    #[test]
    fn a_file_label_does_not_hide_the_extension() {
        assert_eq!(file_label("nota.pdf", 60), "nota.pdf");
        let long = file_label(&format!("fatura.pdf{}.exe", " ".repeat(90)), 60);
        assert!(long.starts_with("fatura.pdf") && long.ends_with(".exe") && long.chars().count() == 60);
        assert_eq!(file_label("fatura\u{202e}fdp.exe", 60), "fatura\u{fffd}fdp.exe");
        assert!(file_label(&format!("{}.automaticDestinations-ms", "a".repeat(70)), 60).ends_with("….automaticDestinations-ms"));
        assert!(file_label(&format!("a.{}", "b".repeat(90)), 60).chars().count() == 60);
        assert_eq!(file_label("ééé", 1), "…");
    }

    #[test]
    fn pinned_first_and_windows_in_the_right_app() {
        let pinned_apps = [app("Edge", r"C:\e.exe"), app("Loja!App", "")];
        let everything = [app("Bloco", r"C:\n.exe")];
        let js = [
            win_of(1, r"C:\N.EXE", None, false),
            win_of(2, r"C:\e.exe", None, true),
            win_of(3, r"C:\host.exe", Some("loja!app"), false),
            win_of(4, r"C:\x\Solto.exe", None, false),
            win_of(5, r"c:\n.exe", None, false),
        ];
        let r = group_up(&pinned_apps, &everything, &js);
        let v: Vec<_> = r.iter().map(|i| (i.app.name.as_str(), i.pinned, i.windows.clone(), i.is_active)).collect();
        assert_eq!(v, [("Edge", true, vec![2], true), ("Loja!App", true, vec![3], false), ("Bloco", false, vec![1, 5], false), ("Solto", false, vec![4], false)]);
    }
    #[test]
    fn reads_and_formats_free_time() {
        for (text, seg) in [
            ("15", Some(900)),
            ("2,5", Some(150)),
            ("45s", Some(45)),
            ("15 min", Some(900)),
            ("1h", Some(3600)),
            ("1h30", Some(5400)),
            ("1h 30m 15s", Some(5415)),
            ("2m30", Some(150)),
            ("1:30", Some(90)),
            ("0:45", Some(45)),
            ("1:05:00", Some(3900)),
            ("24h", Some(86400)),
            ("2 hours 5 minutes", Some(7500)),
            ("1 Std. 30 Min", Some(5400)),
            ("1時間30分", Some(5400)),
            ("5分钟", Some(300)),
            ("1시간 30분 5초", Some(5405)),
            ("0", None),
            ("5é", None),
            ("", None),
            ("10 20", None),
            ("abc", None),
            ("25h", None),
            ("1:70:00", None),
        ] {
            assert_eq!(read_time(text), seg, "{text}");
        }
        assert_eq!([45, 900, 3905].map(format_time), ["0:45", "15:00", "1:05:05"]);
    }
}
