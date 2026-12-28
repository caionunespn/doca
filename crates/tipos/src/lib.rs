//! O que as partes trocam entre si. Sem nada de Windows aqui.
mod edicao;
mod espaco;

pub use edicao::Edicao;
pub use espaco::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Um HWND. Número simples para poder atravessar threads.
pub type Janela = isize;

/// Pixels BGRA com alfa pré-multiplicado, linha a linha, sem sobra.
#[derive(Clone, Debug, PartialEq)]
pub struct Imagem {
    pub largura: u32,
    pub altura: u32,
    pub bgra: Vec<u8>,
}

/// O nome de um arquivo em até `maximo` letras, sem esconder o que ele é: corta no meio, porque a extensão fica no
/// fim, e troca os caracteres invisíveis que inverteriam a ordem das letras.
pub fn nome_de_arquivo(nome: &str, maximo: usize) -> String {
    let estranho = |c: char| c.is_control() || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let v: Vec<char> = nome.chars().map(|c| if estranho(c) { '\u{fffd}' } else { c }).collect();
    if v.len() <= maximo {
        return v.into_iter().collect();
    }
    let extensao = v.iter().rev().position(|c| *c == '.').map_or(0, |n| n + 1);
    let fim = (maximo / 3).max(8).max(extensao).min(maximo.saturating_sub(1));
    v[..maximo.saturating_sub(fim + 1)].iter().chain(&['…']).chain(&v[v.len() - fim..]).collect()
}

/// Um programa do menu Iniciar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    /// O nome de análise dentro de `shell:AppsFolder`: o AUMID, ou o que o Windows usa no lugar dele.
    /// Para um programa aberto que não está no menu, o caminho do executável.
    pub id: String,
    pub nome: String,
    /// O executável, quando se sabe qual é.
    pub exe: Option<PathBuf>,
}

/// O que distingue uma pasta posta na dock de um programa, no começo do `id`.
pub const PASTA: &str = "pasta:";
/// O mesmo para uma pasta do launchpad, que abre todos os apps dela.
pub const GRUPO: &str = "grupo:";
/// O `id` da Lixeira na dock: o nome de análise dela no shell.
pub const LIXEIRA: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

impl App {
    /// Uma pasta como ícone da dock.
    pub fn de_pasta(caminho: &Path) -> App {
        let nome = caminho.file_name().unwrap_or(caminho.as_os_str()).to_string_lossy().into_owned();
        App { id: format!("{PASTA}{}", caminho.display()), nome, exe: None }
    }
    pub fn pasta(&self) -> Option<&Path> {
        self.id.strip_prefix(PASTA).map(Path::new)
    }
    /// A pasta do launchpad com este nome como ícone da dock.
    pub fn de_grupo(nome: &str) -> App {
        App { id: format!("{GRUPO}{nome}"), nome: nome.into(), exe: None }
    }
    pub fn grupo(&self) -> Option<&str> {
        self.id.strip_prefix(GRUPO)
    }
    pub fn lixeira(&self) -> bool {
        self.id == LIXEIRA
    }
    /// Vem com o Windows, como o Explorador: não há o que desinstalar.
    pub fn do_windows(&self) -> bool {
        let pasta = std::env::var_os("windir").map(|p| p.to_string_lossy().to_lowercase() + "\\");
        self.exe.as_ref().zip(pasta).is_some_and(|(e, p)| e.to_string_lossy().to_lowercase().starts_with(&p))
    }
}

/// Uma janela que mereceria um botão na barra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JanelaInfo {
    pub id: Janela,
    pub titulo: String,
    pub exe: Option<PathBuf>,
    /// Só quando a janela ou o pacote dela declara um.
    pub aumid: Option<String>,
    pub minimizada: bool,
    pub ativa: bool,
}

/// Uma janela aberta, para o Alt+Tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Aberta {
    pub janela: Janela,
    pub titulo: String,
    pub minimizada: bool,
    pub app: App,
    pub icone: Option<Arc<Imagem>>,
}

/// Um ícone da dock.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemDock {
    pub app: App,
    pub fixado: bool,
    pub janelas: Vec<Janela>,
    pub ativo: bool,
    pub icone: Option<Arc<Imagem>>,
    pub marca: Marca,
}

/// O que um programa põe por cima do próprio ícone na barra.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Marca {
    /// Quantas coisas não lidas, quando dá para saber.
    pub contagem: Option<u32>,
    /// A figura pequena que o programa mandou.
    pub selo: Option<Arc<Imagem>>,
    pub progresso: Option<Progresso>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progresso {
    /// Andando sem dizer quanto falta.
    Sem,
    /// De 0 a 1.
    Normal(f32),
    Pausado(f32),
    Erro(f32),
}

/// Um arquivo, pasta ou página que um app abriu há pouco, ou algo dentro de uma pasta.
#[derive(Clone, Debug, PartialEq)]
pub struct Recente {
    pub nome: String,
    /// O nome de análise no shell: um caminho, quase sempre.
    pub alvo: String,
}

/// Aplicativos juntos num ícone só do launchpad.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastaLaunchpad {
    pub nome: String,
    /// Os `id` dos apps, na ordem.
    pub apps: Vec<String>,
}

/// Um ícone do launchpad.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemLaunchpad {
    pub app: App,
    pub fixado: bool,
    pub icone: Option<Arc<Imagem>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Rede {
    #[default]
    Nenhuma,
    Cabo,
    /// Barras de sinal, de 0 a 4.
    Wifi(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bateria {
    /// De 0 a 1.
    pub carga: f32,
    pub carregando: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// De 0 a 1.
    pub nivel: f32,
    pub mudo: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Status {
    /// No formato do usuário, por exemplo "14:32".
    pub hora: String,
    /// Curta, por exemplo "sex., 25 de dez.".
    pub data: String,
    pub rede: Rede,
    pub bateria: Option<Bateria>,
    pub volume: Option<Volume>,
    pub uso: Uso,
    /// Só com mais de um instalado.
    pub teclado: Option<Teclado>,
    /// Quem está ouvindo agora; `None` se ninguém.
    pub microfone: Option<Microfone>,
    /// Quem está com a câmera aberta.
    pub camera: Vec<Quem>,
}

/// Os teclados instalados e o que está em uso na janela da frente.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Teclado {
    pub atual: usize,
    pub todos: Vec<Escrita>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Escrita {
    /// O número que o Windows dá a ela.
    pub id: isize,
    /// O que cabe na barra, como "PT".
    pub sigla: String,
    pub nome: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Microfone {
    pub quem: Vec<Quem>,
    /// Todos os microfones ligados estão calados.
    pub mudo: bool,
}

/// Um programa que usa algo do computador: o executável ou o pacote da Loja, e como chamá-lo.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Quem {
    pub id: String,
    pub nome: String,
}

/// Quanto um programa está pesando, somados os processos dele.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Peso {
    /// O caminho do executável.
    pub id: String,
    pub nome: String,
    pub icone: Option<Arc<Imagem>>,
    /// De 0 a 1, do computador inteiro.
    pub processador: f32,
    /// Em bytes.
    pub memoria: u64,
    /// No modo de eficiência, a pedido da pessoa.
    pub calmo: bool,
    /// Faz parte do Windows: não se acalma nem se fecha daqui.
    pub do_windows: bool,
}

/// Algo que o próprio programa oferece no menu dele, como "Nova janela anônima".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tarefa {
    pub nome: String,
    pub programa: PathBuf,
    pub argumentos: String,
    pub pasta: String,
}

/// O que o menu de um app oferece além das ações da Doca.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DoApp {
    pub recentes: Vec<Recente>,
    pub tarefas: Vec<Tarefa>,
}

/// De 0 a 1, arredondado para não avisar a cada tremida.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Uso {
    pub processador: f32,
    pub memoria: f32,
}

/// O que a pessoa escolhe na janela de configurações.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Opcoes {
    /// Esconde a barra do Windows e fica no lugar dela.
    pub no_lugar_da_barra: bool,
    /// O que cada barra faz longe do ponteiro.
    pub icones: Recolher,
    pub relogio: Recolher,
    /// As janelas usam a tela toda e a dock fica por cima, em vez de parar acima dela.
    pub janelas_por_baixo: bool,
    /// Em por cento, dentro de `TAMANHOS`.
    pub tamanho: u8,
    /// Em pé, os pontos abaixo são contados ao longo do lado e para longe dele.
    pub lado: Lado,
    /// O ponto da tela em que a dock fica: de -2, na esquerda, a 2, com 0 no meio.
    pub coluna: i8,
    /// E de 0, embaixo, a 4, no alto.
    pub linha: u8,
    /// O mesmo para a barra do relógio. Na mesma linha dos ícones ela fica sempre numa ponta.
    pub relogio_coluna: i8,
    pub relogio_linha: u8,
    /// As duas barras viraram uma só, que anda e se recolhe com a dos ícones.
    pub juncao: Juncao,
    /// O lugar das barras na outra orientação, deitada ou em pé.
    pub outro: Lugar,
    /// A tecla Windows abre o launchpad.
    pub tecla_windows: bool,
    /// O Alt+Tab daqui no lugar do que é do Windows.
    pub alt_tab: bool,
    pub iniciar_com_windows: bool,
    pub guardar_copiados: bool,
    /// A miniatura de cada captura de tela, por uns segundos junto da dock.
    pub mostrar_captura: bool,
    /// Perguntar ao GitHub, ao abrir e uma vez por dia, se há versão nova. Instalar é sempre a pessoa que manda.
    pub procurar_atualizacao: bool,
    pub idioma: Idioma,
    pub aparencia: Aparencia,
}

/// Em que língua a Doca fala.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Idioma {
    /// A do Windows.
    #[default]
    Windows,
    Portugues,
    Ingles,
    Espanhol,
    Frances,
    Alemao,
    Japones,
    Chines,
    Coreano,
}

/// A borda da tela em que a dock vive; nos lados, ela fica em pé.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lado {
    Embaixo,
    Cima,
    Esquerda,
    Direita,
}

impl Lado {
    pub fn em_pe(self) -> bool {
        matches!(self, Lado::Esquerda | Lado::Direita)
    }
    pub fn oposto(self) -> Lado {
        match self {
            Lado::Embaixo => Lado::Cima,
            Lado::Cima => Lado::Embaixo,
            Lado::Esquerda => Lado::Direita,
            Lado::Direita => Lado::Esquerda,
        }
    }
}

/// Onde estão as duas barras.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lugar {
    pub lado: Lado,
    pub coluna: i8,
    pub linha: u8,
    pub relogio_coluna: i8,
    pub relogio_linha: u8,
    pub juncao: Juncao,
}

impl Default for Lugar {
    /// O da orientação que ainda não foi usada: em pé, à esquerda.
    fn default() -> Self {
        Lugar { lado: Lado::Esquerda, coluna: 0, linha: 0, relogio_coluna: 2, relogio_linha: 0, juncao: Juncao::Nenhuma }
    }
}

impl Opcoes {
    /// O que a barra dos ícones, ou a do relógio, faz longe do ponteiro. Juntas, uma não tem como sair da tela sem
    /// a outra: a que se esconderia fica recolhida.
    pub fn modo(&self, relogio: bool) -> Recolher {
        let (dela, outra) = if relogio { (self.relogio, self.icones) } else { (self.icones, self.relogio) };
        if self.juncao != Juncao::Nenhuma && dela == Recolher::Esconder && outra != Recolher::Esconder {
            Recolher::Um
        } else {
            dela
        }
    }
    pub fn lugar(&self) -> Lugar {
        Lugar { lado: self.lado, coluna: self.coluna, linha: self.linha, relogio_coluna: self.relogio_coluna, relogio_linha: self.relogio_linha, juncao: self.juncao }
    }
    fn por_lugar(&mut self, l: Lugar) {
        (self.lado, self.coluna, self.linha, self.relogio_coluna, self.relogio_linha, self.juncao) = (l.lado, l.coluna, l.linha, l.relogio_coluna, l.relogio_linha, l.juncao);
    }
    /// Deita a dock ou a põe em pé. Cada orientação lembra o lugar das suas barras.
    pub fn orientar(&mut self, em_pe: bool) {
        if self.lado.em_pe() != em_pe {
            self.encostar();
            let daqui = self.lugar();
            let novo = std::mem::replace(&mut self.outro, daqui);
            self.por_lugar(novo);
            self.encostar();
        }
    }
    /// Passando do meio, os ícones são da borda oposta: assim eles encostam nela e crescem para dentro da tela. O
    /// que se vê fica onde está.
    pub fn encostar(&mut self) {
        // Antes da 0.9.0 o lado da outra orientação não era guardado.
        if self.outro.lado.em_pe() == self.lado.em_pe() {
            self.outro.lado = if self.lado.em_pe() { Lado::Embaixo } else { Lado::Esquerda };
        }
        if self.linha > 2 {
            (self.lado, self.linha, self.relogio_linha) = (self.lado.oposto(), 4 - self.linha.min(4), 4 - self.relogio_linha.min(4));
            self.juncao = match self.juncao {
                Juncao::Acima => Juncao::Abaixo,
                Juncao::Abaixo => Juncao::Acima,
                j => j,
            };
        }
    }
}

/// De que lado dos ícones o relógio está grudado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Juncao {
    Nenhuma,
    Acima,
    Abaixo,
    Esquerda,
    Direita,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Recolher {
    Nunca,
    /// Fica só o primeiro ícone, ou só a hora.
    Um,
    /// Sai da tela e volta pela borda.
    Esconder,
}

/// O jeito do vidro da dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Aparencia {
    pub tema: Tema,
    pub vidro: Vidro,
    pub cor: Cor,
    pub cantos: Cantos,
    pub zoom: Zoom,
    /// Quanto o ícone sob o ponteiro cresce, em por cento, até 90.
    pub lupa: u8,
}

impl Default for Aparencia {
    fn default() -> Self {
        Aparencia { tema: Tema::Automatico, vidro: Vidro::Normal, cor: Cor::Nenhuma, cantos: Cantos::Normais, zoom: Zoom::Onda, lupa: 60 }
    }
}

/// Quem cresce com o ponteiro na dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Zoom {
    /// O ícone apontado e, cada vez menos, os do lado.
    Onda,
    /// Só o apontado, sem mexer nos outros.
    Icone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tema {
    /// O do Windows.
    Automatico,
    Claro,
    Escuro,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Vidro {
    Transparente,
    Normal,
    Fosco,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cor {
    Nenhuma,
    Capa,
    Azul,
    Roxo,
    Rosa,
    Vermelho,
    Laranja,
    Verde,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cantos {
    Retos,
    Normais,
    Redondos,
}

/// O timer ao lado do relógio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timer {
    /// Em segundos.
    pub resta: u32,
    pub total: u32,
    pub pausado: bool,
    /// Fica à mostra até a pessoa ver.
    pub acabou: bool,
    /// O intervalo entre dois pomodoros.
    pub descanso: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PedidoTimer {
    /// Em segundos.
    Comecar(u32),
    /// 25 minutos de trabalho e 5 de descanso, até parar.
    Pomodoro,
    PausarContinuar,
    Parar,
}

/// Onde pôr uma janela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encaixe {
    Esquerda,
    Direita,
    Maximizada,
    OutroMonitor,
}

/// O menor e o maior tamanho da dock. O maior de verdade ainda depende de quantos ícones cabem na tela.
pub const TAMANHOS: std::ops::RangeInclusive<u8> = 70..=130;

impl Default for Opcoes {
    fn default() -> Self {
        Opcoes {
            no_lugar_da_barra: true,
            icones: Recolher::Nunca,
            relogio: Recolher::Nunca,
            janelas_por_baixo: true,
            tamanho: 100,
            lado: Lado::Embaixo,
            coluna: 0,
            linha: 0,
            relogio_coluna: 2,
            relogio_linha: 0,
            juncao: Juncao::Nenhuma,
            outro: Lugar::default(),
            tecla_windows: true,
            alt_tab: true,
            iniciar_com_windows: true,
            guardar_copiados: true,
            mostrar_captura: true,
            procurar_atualizacao: true,
            idioma: Idioma::Windows,
            aparencia: Aparencia::default(),
        }
    }
}

/// Uma saída ou entrada de som.
#[derive(Clone, Debug, PartialEq)]
pub struct Saida {
    pub id: String,
    pub nome: String,
    pub ativa: bool,
}

/// O volume de um programa que está usando o som.
#[derive(Clone, Debug, PartialEq)]
pub struct SomPrograma {
    pub id: String,
    pub nome: String,
    pub icone: Option<Arc<Imagem>>,
    pub nivel: f32,
    pub mudo: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Musica {
    pub titulo: String,
    pub artista: String,
    pub capa: Option<Arc<Imagem>>,
    pub tocando: bool,
    /// Em segundos, no instante do aviso.
    pub posicao: f32,
    /// Zero quando o programa não diz.
    pub duracao: f32,
    pub pode_voltar: bool,
    pub pode_avancar: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Controles {
    pub saidas: Vec<Saida>,
    pub entradas: Vec<Saida>,
    pub programas: Vec<SomPrograma>,
    pub volume: Option<Volume>,
    pub microfone: Option<Volume>,
    /// De 0 a 1; `None` se nenhuma tela deixa mudar.
    pub brilho: Option<f32>,
    pub musica: Option<Musica>,
    /// `None` sem a placa, ou antes da primeira leitura.
    pub wifi: Option<Wifi>,
    pub bluetooth: Option<Bluetooth>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wifi {
    pub ligado: bool,
    pub conectando: bool,
    /// A rede em uso.
    pub rede: Option<String>,
    /// `None`: o Windows não deixa ver sem a permissão de local.
    pub redes: Option<Vec<RedeWifi>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RedeWifi {
    pub nome: String,
    /// O nome com que o Windows a guardou, se já entrou nela.
    pub perfil: Option<String>,
    /// De 0 a 4.
    pub sinal: u8,
    pub conectada: bool,
    pub segura: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bluetooth {
    pub ligado: bool,
    /// Só os pareados.
    pub aparelhos: Vec<Aparelho>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Aparelho {
    pub id: String,
    pub nome: String,
    pub conectado: bool,
    /// Fones e caixas: os que o Windows deixa conectar e desconectar daqui.
    pub de_som: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Controle {
    Volume(f32),
    AlternarMudo,
    UsarSaida(String),
    Microfone(f32),
    AlternarMudoMicrofone,
    /// Todos de uma vez, seja qual for o que um programa escolheu.
    CalarMicrofones(bool),
    UsarEntrada(String),
    VolumePrograma(String, f32),
    MudoPrograma(String),
    Brilho(f32),
    TocarPausar,
    Anterior,
    Proxima,
    /// Em segundos.
    IrPara(f32),
    LigarWifi(bool),
    /// O perfil de uma rede conhecida.
    ConectarWifi(String),
    DesconectarWifi,
    LigarBluetooth(bool),
    /// O id do aparelho, e se é para conectar ou desconectar.
    ConectarBluetooth(String, bool),
}

/// Um ícone de programa em segundo plano, dos que ficam perto do relógio.
#[derive(Clone, Debug, PartialEq)]
pub struct IconeBandeja {
    pub id: String,
    pub dica: String,
    pub icone: Option<Arc<Imagem>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Botao {
    Esquerdo,
    Duplo,
    Direito,
}

/// Uma notificação do Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Aviso {
    pub id: u32,
    /// O AUMID de quem avisou, para abrir ao clicar.
    pub app: String,
    pub nome: String,
    pub titulo: String,
    pub texto: String,
    /// "14:32", ou a data curta se não foi hoje.
    pub hora: String,
}

/// Um resultado da busca que não é um aplicativo.
#[derive(Clone, Debug, PartialEq)]
pub struct Achado {
    pub id: String,
    pub titulo: String,
    /// O caminho do arquivo, a conta digitada ou onde fica nas Configurações.
    pub detalhe: String,
    pub tipo: TipoAchado,
    pub icone: Option<Arc<Imagem>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoAchado {
    Conta,
    Timer,
    Configuracao,
    Arquivo,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AcaoDock {
    /// Clique normal no ícone de um app (id do app).
    Clicou(String),
    /// Clique do meio, ou "Nova janela" no menu.
    NovaJanela(String),
    /// Escolhida pelo título no menu do app.
    IrPara(Janela),
    FecharJanelas(String),
    Fixar(String),
    Desafixar(String),
    ComoAdministrador(String),
    MostrarPasta(String),
    Desinstalar(String),
    /// Encerra o app sem esperar por ele.
    ForcarFechar(String),
    AbrirRecente(String, Recente),
    /// Uma das tarefas que o app põe no próprio menu.
    AbrirTarefa(Tarefa),
    /// Solta a janela neste ponto da tela, em pixels físicos: numa ponta ela se encaixa.
    LevarJanela(Janela, i32, i32),
    /// Mostra a janela ao vivo, pequena, por cima de tudo.
    Flutuar(Janela),
    PararDeFlutuar(Janela),
    /// Passa a janela da frente para o teclado com este número.
    UsarTeclado(isize),
    /// Cala ou devolve todos os microfones ligados.
    CalarMicrofone(bool),
    Pesos(PedidoPeso),
    /// Arquivos soltos num ícone.
    Soltou(String, Vec<PathBuf>),
    /// Uma pasta solta na ilha, fora dos ícones.
    FixarPasta(PathBuf),
    /// Põe ou tira a Lixeira e os Downloads.
    AlternarLixeira,
    AlternarDownloads,
    EsvaziarLixeira,
    /// Minimiza tudo, ou devolve o que estava aberto.
    AreaDeTrabalho,
    Encaixar(Janela, Encaixe),
    Timer(PedidoTimer),
    Espaco(PedidoEspaco),
    Musica(Controle),
    /// A nova ordem dos fixados, depois de arrastar.
    Reordenou(Vec<String>),
    AbrirLaunchpad,
    /// Clique na rede: o painel, já com a lista do Wi-Fi.
    AbrirRede,
    /// Clique na capa da música ou na bateria.
    AbrirPainel,
    /// Clique no relógio.
    AbrirAvisos,
    AbrirCopiados,
    /// Abre o Gerenciador de Tarefas.
    AbrirTarefas,
    /// Um endereço `ms-settings:` fixo no código.
    AbrirConfiguracao(&'static str),
    Energia(Energia),
    /// O X na prévia de uma janela.
    FecharJanela(Janela),
    /// Uma opção mudou; vem o conjunto inteiro, já com a mudança.
    Opcoes(Opcoes),
    MudarVolume(f32),
    /// A roda no ícone de um programa, em passos: só o som dele.
    VolumeDoApp(String, f32),
    AlternarMudo,
    ProcurarAtualizacao,
    /// Baixar e instalar a que foi achada.
    Atualizar,
    AbrirPagina(Pagina),
    /// "Sair da Doca", no menu do fundo.
    Sair,
}

/// O cartão de quem está pesando.
#[derive(Clone, Debug, PartialEq)]
pub enum PedidoPeso {
    /// Passa a querer a lista, de tempos em tempos.
    Abriu,
    Fechou,
    /// Põe ou tira o programa do modo de eficiência.
    Acalmar(String, bool),
    Fechar(String),
}

/// O que se sabe de uma versão mais nova.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Atualizacao {
    #[default]
    NaoProcurou,
    Procurando,
    EmDia,
    /// O número dela.
    Ha(String),
    Instalando,
    /// O que dizer à pessoa.
    Falhou(String),
}

/// As únicas páginas da internet que a Doca abre, no navegador da pessoa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pagina {
    Projeto,
    Licenca,
    Novidades,
}

impl Pagina {
    pub fn endereco(self) -> &'static str {
        match self {
            Pagina::Projeto => "https://github.com/caionunespn/doca",
            Pagina::Licenca => "https://github.com/caionunespn/doca/blob/main/LICENSE",
            Pagina::Novidades => "https://github.com/caionunespn/doca/releases/latest",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Energia {
    Bloquear,
    Suspender,
    Reiniciar,
    Desligar,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AcaoLaunchpad {
    Abrir(String),
    Fixar(String),
    Desafixar(String),
    ComoAdministrador(String),
    MostrarPasta(String),
    Desinstalar(String),
    /// O texto mudou; os achados dele voltam por `achados`. Vazio quando a busca foi limpa.
    Buscar(String),
    /// Abrir o arquivo ou a configuração; numa conta, copiar o resultado.
    AbrirAchado(Achado),
    /// Pôr na dock a pasta com este nome.
    FixarGrupo(String),
    /// As pastas mudaram; vem o conjunto inteiro.
    Pastas(Vec<PastaLaunchpad>),
    /// Já começou a fechar, por Esc, clique fora ou perda de foco.
    Fechou,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AcaoPainel {
    Controle(Controle),
    /// Com o ponto da tela, em pixels físicos, onde o menu do programa deve aparecer.
    Bandeja(String, Botao, i32, i32),
    AbrirAviso(Aviso),
    TirarAviso(u32),
    LimparAvisos,
    /// Um endereço `ms-settings:` fixo no código.
    AbrirConfiguracao(&'static str),
    Fechou,
}

/// Lê um tempo livre (em segundos, de 1 s a 24 h): `15`, `2,5`, `90s`, `1h30`, `1:30`, `1:05:00`.
pub fn ler_tempo(texto: &str) -> Option<u32> {
    const MAXIMO: f64 = 24.0 * 3600.0;
    let s = texto.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    if s.contains(':') {
        let partes: Vec<u32> = s.split(':').map(|p| (!p.is_empty()).then(|| p.parse().ok()).flatten()).collect::<Option<_>>()?;
        let seg = match partes.as_slice() {
            [m, s] => m.checked_mul(60)?.checked_add(*s)?,
            [h, m, s] if *m < 60 && *s < 60 => h.checked_mul(3600)?.checked_add(m * 60)?.checked_add(*s)?,
            _ => return None,
        };
        return (1..=MAXIMO as u32).contains(&seg).then_some(seg);
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut total = 0.0f64;
    let mut partes = 0u32;
    let mut ultima: Option<char> = None;
    let mut explicita = false;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let ini = i;
        let mut ponto = false;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || (!ponto && matches!(bytes[i], b'.' | b','))) {
            ponto |= matches!(bytes[i], b'.' | b',');
            i += 1;
        }
        if i == ini {
            return None;
        }
        let num: f64 = s[ini..i].replace(',', ".").parse().ok()?;
        if !num.is_finite() || num < 0.0 {
            return None;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let u_ini = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'0'..=b'9' | b'.' | b',') {
            i += 1;
        }
        let u = &s[u_ini..i];
        // Abreviada, como em "2 Std. 5 Min.".
        if !u.is_empty() && bytes.get(i) == Some(&b'.') {
            i += 1;
        }
        let (fator, prox) = match u {
            "h" | "hr" | "hrs" | "hora" | "horas" | "hour" | "hours" | "heure" | "heures" | "std" | "stunde" | "stunden" | "時間" | "小时" | "小時" | "시간" => {
                explicita = true;
                (3600.0, 'h')
            }
            "m" | "min" | "mins" | "minuto" | "minutos" | "minute" | "minutes" | "minuten" | "分" | "分钟" | "分鐘" | "분" => {
                explicita = true;
                (60.0, 'm')
            }
            "s" | "seg" | "segs" | "segundo" | "segundos" | "sec" | "secs" | "second" | "seconds" | "seconde" | "secondes" | "sek" | "sekunde" | "sekunden" | "秒" | "초" => {
                explicita = true;
                (1.0, 's')
            }
            "" => match ultima {
                None => (60.0, 'm'),
                Some('h') if explicita => (60.0, 'm'),
                Some('m') if explicita => (1.0, 's'),
                _ => return None,
            },
            _ => return None,
        };
        total += num * fator;
        ultima = Some(prox);
        partes += 1;
    }
    if partes == 0 || !total.is_finite() {
        return None;
    }
    let seg = total.round();
    (1.0..=MAXIMO).contains(&seg).then_some(seg as u32)
}

pub fn formatar_tempo(segundos: u32) -> String {
    match segundos / 3600 {
        0 => format!("{}:{:02}", segundos / 60, segundos % 60),
        h => format!("{h}:{:02}:{:02}", segundos / 60 % 60, segundos % 60),
    }
}

/// Junta fixados e janelas abertas nos ícones da dock: primeiro os fixados, na ordem deles, depois
/// os abertos, na ordem em que apareceram.
pub fn agrupar(fixados: &[App], instalados: &[App], janelas: &[JanelaInfo]) -> Vec<ItemDock> {
    let mut itens: Vec<ItemDock> = fixados.iter().map(|a| ItemDock { app: a.clone(), fixado: true, janelas: vec![], ativo: false, icone: None, marca: Marca::default() }).collect();
    for j in janelas {
        let i = match itens.iter().position(|i| pertence(j, &i.app)) {
            Some(i) => i,
            None => {
                let app = instalados.iter().find(|a| pertence(j, a)).cloned().or_else(|| {
                    let exe = j.exe.clone()?;
                    let nome = exe.file_stem().map(|n| n.to_string_lossy().into_owned())?;
                    Some(App { id: exe.to_string_lossy().into_owned(), nome, exe: Some(exe) })
                });
                let Some(app) = app else { continue };
                itens.push(ItemDock { app, fixado: false, janelas: vec![], ativo: false, icone: None, marca: Marca::default() });
                itens.len() - 1
            }
        };
        itens[i].janelas.push(j.id);
        itens[i].ativo |= j.ativa;
    }
    itens
}

fn pertence(j: &JanelaInfo, a: &App) -> bool {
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
mod testes {
    use super::*;
    fn app(id: &str, exe: &str) -> App {
        App { id: id.into(), nome: id.into(), exe: (!exe.is_empty()).then(|| exe.into()) }
    }
    fn jan(id: Janela, exe: &str, aumid: Option<&str>, ativa: bool) -> JanelaInfo {
        JanelaInfo { id, titulo: String::new(), exe: Some(exe.into()), aumid: aumid.map(Into::into), minimizada: false, ativa }
    }
    #[test]
    fn nome_de_arquivo_nao_esconde_a_extensao() {
        assert_eq!(nome_de_arquivo("nota.pdf", 60), "nota.pdf");
        let longo = nome_de_arquivo(&format!("fatura.pdf{}.exe", " ".repeat(90)), 60);
        assert!(longo.starts_with("fatura.pdf") && longo.ends_with(".exe") && longo.chars().count() == 60);
        assert_eq!(nome_de_arquivo("fatura\u{202e}fdp.exe", 60), "fatura\u{fffd}fdp.exe");
        assert!(nome_de_arquivo(&format!("{}.automaticDestinations-ms", "a".repeat(70)), 60).ends_with("….automaticDestinations-ms"));
        assert!(nome_de_arquivo(&format!("a.{}", "b".repeat(90)), 60).chars().count() == 60);
        assert_eq!(nome_de_arquivo("ééé", 1), "…");
    }

    #[test]
    fn fixados_primeiro_e_janelas_no_app_certo() {
        let fixados = [app("Edge", r"C:\e.exe"), app("Loja!App", "")];
        let todos = [app("Bloco", r"C:\n.exe")];
        let js = [
            jan(1, r"C:\N.EXE", None, false),
            jan(2, r"C:\e.exe", None, true),
            jan(3, r"C:\host.exe", Some("loja!app"), false),
            jan(4, r"C:\x\Solto.exe", None, false),
            jan(5, r"c:\n.exe", None, false),
        ];
        let r = agrupar(&fixados, &todos, &js);
        let v: Vec<_> = r.iter().map(|i| (i.app.nome.as_str(), i.fixado, i.janelas.clone(), i.ativo)).collect();
        assert_eq!(v, [("Edge", true, vec![2], true), ("Loja!App", true, vec![3], false), ("Bloco", false, vec![1, 5], false), ("Solto", false, vec![4], false)]);
    }
    #[test]
    fn le_e_formata_tempo_livre() {
        for (texto, seg) in [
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
            assert_eq!(ler_tempo(texto), seg, "{texto}");
        }
        assert_eq!([45, 900, 3905].map(formatar_tempo), ["0:45", "15:00", "1:05:05"]);
    }
}
