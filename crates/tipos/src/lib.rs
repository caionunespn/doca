//! O que as partes trocam entre si. Sem nada de Windows aqui.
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
}

/// De 0 a 1, arredondado para não avisar a cada tremida.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Uso {
    pub processador: f32,
    pub memoria: f32,
}

/// O que a pessoa liga e desliga no menu do fundo da dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Opcoes {
    /// Esconde a barra do Windows e fica no lugar dela.
    pub no_lugar_da_barra: bool,
    pub esconder_sozinha: bool,
    /// Longe do ponteiro, só o primeiro ícone fica à vista.
    pub so_o_primeiro: bool,
    /// As janelas usam a tela toda e a dock fica por cima, em vez de parar acima dela.
    pub janelas_por_baixo: bool,
    /// Em por cento, dentro de `TAMANHOS`.
    pub tamanho: u8,
    /// O ponto da tela em que a dock fica: de -2, na esquerda, a 2, com 0 no meio.
    pub coluna: i8,
    /// E de 0, embaixo, a 4, no alto.
    pub linha: u8,
    /// A tecla Windows abre o launchpad.
    pub tecla_windows: bool,
    pub iniciar_com_windows: bool,
    pub guardar_copiados: bool,
    pub aparencia: Aparencia,
}

/// O jeito do vidro da dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Aparencia {
    pub tema: Tema,
    pub vidro: Vidro,
    pub cor: Cor,
    pub cantos: Cantos,
    /// Quanto o ícone sob o ponteiro cresce, em por cento, até 90.
    pub lupa: u8,
}

impl Default for Aparencia {
    fn default() -> Self {
        Aparencia { tema: Tema::Automatico, vidro: Vidro::Normal, cor: Cor::Nenhuma, cantos: Cantos::Normais, lupa: 60 }
    }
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
    /// Em minutos.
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

/// O menor e o maior tamanho da dock.
pub const TAMANHOS: std::ops::RangeInclusive<u8> = 60..=140;

impl Default for Opcoes {
    fn default() -> Self {
        Opcoes { no_lugar_da_barra: true, esconder_sozinha: false, so_o_primeiro: false, janelas_por_baixo: true, tamanho: 100, coluna: 0, linha: 0, tecla_windows: true, iniciar_com_windows: true, guardar_copiados: true, aparencia: Aparencia::default() }
    }
}

/// Uma saída de som.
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
    pub programas: Vec<SomPrograma>,
    pub volume: Option<Volume>,
    /// De 0 a 1; `None` se nenhuma tela deixa mudar.
    pub brilho: Option<f32>,
    pub musica: Option<Musica>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Controle {
    Volume(f32),
    AlternarMudo,
    UsarSaida(String),
    VolumePrograma(String, f32),
    MudoPrograma(String),
    Brilho(f32),
    TocarPausar,
    Anterior,
    Proxima,
    /// Em segundos.
    IrPara(f32),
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
    Musica(Controle),
    /// A nova ordem dos fixados, depois de arrastar.
    Reordenou(Vec<String>),
    AbrirLaunchpad,
    AbrirRede,
    /// Clique no volume, na bateria ou no uso.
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
    /// Uma opção mudou no menu do fundo; vem o conjunto inteiro, já com a mudança.
    Opcoes(Opcoes),
    MudarVolume(f32),
    AlternarMudo,
    /// "Sair da Doca", no menu do fundo.
    Sair,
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
    fn fixados_primeiro_e_janelas_no_app_certo() {
        let fixados = [app("Edge", r"C:\e.exe"), app("Loja!App", "")];
        let todos = [app("Bloco", r"C:\n.exe")];
        let js = [jan(1, r"C:\N.EXE", None, false), jan(2, r"C:\e.exe", None, true), jan(3, r"C:\host.exe", Some("loja!app"), false), jan(4, r"C:\x\Solto.exe", None, false), jan(5, r"c:\n.exe", None, false)];
        let r = agrupar(&fixados, &todos, &js);
        let v: Vec<_> = r.iter().map(|i| (i.app.nome.as_str(), i.fixado, i.janelas.clone(), i.ativo)).collect();
        assert_eq!(v, [("Edge", true, vec![2], true), ("Loja!App", true, vec![3], false), ("Bloco", false, vec![1, 5], false), ("Solto", false, vec![4], false)]);
    }
}
