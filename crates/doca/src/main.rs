//! Junta as partes: um laço de mensagens, e tudo que acontece vira um `Evento` numa fila só.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod alivio;
mod config;
mod energia;
mod espacos;
mod estado;
mod icones;
mod inicio;
mod pedidos_de_espaco;
mod pesos;
mod timer;
mod volume;

use config::Config;
use doca_apps::Desinstalador;
use doca_atualizacao::Nova;
use doca_avisos::Avisos;
use doca_bandeja::Bandeja;
use doca_copiados::{Captura, Copiados};
use doca_dock::{Dock, Flutuante};
use doca_idioma::{t, tf};
use doca_launchpad::Launchpad;
use doca_painel::{Aba, Painel};
use doca_teclas::Toque;
use doca_tipos::*;
use estado::{Estado, Fazer};
use smooth_compose::Gfx;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Cobre o ícone ampliado da dock e o do launchpad até uma escala de 150%.
const LADO: u32 = 128;
/// A classe da janela que recebe os avisos do sistema.
const CENTRAL: PCWSTR = w!("DocaCentral");
const ACORDA: u32 = WM_APP;

/// Os atalhos: abrir o launchpad, o mesmo pela tecla Windows (veja `doca_teclas`) e os copiados.
const LAUNCHPAD: i32 = 1;
const TECLA_WINDOWS: i32 = 2;
const COPIADOS: i32 = 3;

enum Evento {
    /// A pessoa confirmou, para este espaço como ele estava na pergunta.
    ApagarEspaco(Espaco),
    Janelas(Vec<JanelaInfo>, bool),
    Status(Status),
    Apps(Vec<App>),
    Icone(String, Option<Imagem>),
    /// Com a posição da dock de onde veio.
    Dock(usize, AcaoDock),
    Launchpad(AcaoLaunchpad),
    Painel(AcaoPainel),
    Achados(String, Vec<Achado>),
    Controles(Controles),
    Bandeja(Vec<IconeBandeja>),
    Avisos(Vec<Aviso>),
    LeitorDeAvisos(std::result::Result<Avisos, String>),
    Atalho(i32),
    /// Win+número e o Alt+Tab.
    Tecla(Toque),
    /// Mais um segundo do timer.
    Segundo,
    Marcas(HashMap<Janela, Marca>),
    Musica(Option<Musica>),
    /// O id do app e como ficou o volume dele.
    VolumeDoApp(String, Volume),
    Pesos(Vec<Peso>),
    /// Se está vazia.
    Lixeira(bool),
    Captura(Captura),
    TelaMudou,
    HoraDeProcurar,
    Procurou(std::result::Result<Option<Nova>, String>),
    NaoAtualizou(String),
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
            WM_HOTKEY => fila.por(Evento::Atalho(w.0 as i32)),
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
    /// Uma por monitor, a do principal primeiro.
    docks: Vec<Dock>,
    monitores: Vec<isize>,
    flutuantes: Vec<Flutuante>,
    /// Só com o cartão deles aberto.
    pesos: Option<pesos::Vigia>,
    launchpad: Launchpad,
    painel: Painel,
    copiados: Copiados,
    gfx: Rc<Gfx>,
    pede_icone: Sender<App>,
    /// O que os menus dos grupos mostram, lido pela dock na hora de abrir um.
    grupos: Grupos,
    timer: Option<timer::Contagem>,
    /// Enquanto existir, chega um `Segundo` por segundo.
    pulso: Option<Arc<()>>,
    /// Parados em tela cheia, quando ninguém vê a dock.
    vigia_status: Option<doca_status::Vigia>,
    vigia_musica: Option<doca_controles::VigiaMusica>,
    musica: Option<Musica>,
    lixeira_vazia: Option<bool>,
    viu_lixeira: Option<Instant>,
    /// Para uma thread só, na ordem: com o som parado o Windows leva até um terço de segundo para acordá-lo.
    age: Sender<Controle>,
    gira: Sender<volume::Giro>,
    arquivo: Option<std::path::PathBuf>,
    primeira_vez: bool,
    escondendo: bool,
    opcoes: Opcoes,
    status: Status,
    titulos: Vec<(Janela, String)>,
    cheia: bool,
    /// A tela mudou durante uma tela cheia.
    tela_adiada: bool,
    /// Cresce a cada letra: uma busca com número velho para.
    busca: Arc<AtomicU64>,
    /// O clique que abre o painel é o mesmo que acabou de fechá-lo, por ter sido fora dele.
    painel_fechou: Option<Instant>,
    tecla: Option<doca_teclas::Vigia>,
    bandeja: Option<Bandeja>,
    alivio: Option<alivio::Alivio>,
    /// Esconde de novo a barra que o Explorer mostra por conta própria.
    vigia_da_barra: Option<doca_barra::Vigia>,
    /// Só com o painel aberto: fechado, ninguém fica olhando som, música e avisos.
    controles: Option<doca_controles::Vigia>,
    avisos: Option<Avisos>,
    atualizacao: Atualizacao,
    nova: Option<Nova>,
    /// Um espaço está sendo remontado; só um por vez.
    remontando: Arc<AtomicBool>,
}

type Grupos = Rc<RefCell<HashMap<String, Vec<Recente>>>>;

impl Doca {
    fn tratar(&mut self, eventos: Vec<Evento>) -> bool {
        let (mut dock, mut launchpad, mut tela) = (false, false, false);
        for e in eventos {
            match e {
                // O título de uma janela de dentro ou uma que nem aparece também avisam. Na primeira vez ainda não há vigia.
                Evento::Janelas(js, cheia) if js == self.estado.janelas && cheia == self.cheia && self.vigia_status.is_some() => self.ver_lixeira(),
                Evento::Janelas(js, cheia) => {
                    self.titulos = js.iter().map(|j| (j.id, j.titulo.clone())).collect();
                    self.cheia = cheia;
                    self.estado.janelas(js);
                    self.docks.iter().for_each(|d| d.titulos(&self.titulos));
                    _ = self.docks.first().map(|d| d.mostrar(!cheia));
                    if cheia {
                        self.docks.iter().for_each(Dock::sem_captura);
                    }
                    self.ver_lixeira();
                    self.vigiar_ou_nao();
                    dock = true;
                }
                Evento::Status(s) => self.mostrar_status(s),
                Evento::Pesos(p) => self.docks.iter().for_each(|d| d.pesos(&p)),
                Evento::Apps(apps) if apps.is_empty() || apps == self.estado.instalados => {}
                Evento::Apps(apps) => {
                    self.estado.instalados = apps;
                    if std::mem::take(&mut self.primeira_vez) {
                        self.estado.fixados = config::iniciais(&self.estado.instalados);
                        self.estado.fixados.extend(doca_apps::downloads().map(|p| App::de_pasta(&p)));
                        self.estado.fixados.push(estado::lixeira());
                        self.gravar();
                    }
                    (dock, launchpad) = (true, true);
                }
                Evento::Icone(id, imagem) => {
                    self.estado.icones.insert(id, imagem.map(Arc::new));
                    (dock, launchpad) = (true, true);
                }
                Evento::Dock(i, a) => {
                    let fixados = self.estado.fixados.clone();
                    if !self.acao_dock(i, a) {
                        return false;
                    }
                    dock = true;
                    launchpad |= self.salvar_se_mudou(&fixados);
                }
                Evento::Launchpad(a) => {
                    let fixados = self.estado.fixados.clone();
                    self.acao_launchpad(a);
                    if self.salvar_se_mudou(&fixados) {
                        (dock, launchpad) = (true, true);
                    }
                }
                Evento::Painel(a) => self.acao_painel(a),
                Evento::Achados(texto, achados) => self.launchpad.achados(&texto, &achados),
                Evento::Controles(c) => self.painel.controles(&c),
                Evento::Bandeja(icones) => self.painel.bandeja(&icones),
                Evento::Avisos(avisos) => self.painel.avisos(Some(&avisos)),
                Evento::LeitorDeAvisos(Ok(a)) => self.avisos = self.painel.aberto().map(|_| a),
                Evento::LeitorDeAvisos(Err(e)) => {
                    eprintln!("doca: {e}");
                    self.painel.avisos(None);
                }
                Evento::Tecla(Toque::Troca(vk, shift)) => self.trocar(vk, shift),
                Evento::Tecla(Toque::Soltou) => {
                    if let Some(j) = self.docks.first().and_then(Dock::escolhida_da_troca) {
                        self.acao_dock(0, AcaoDock::IrPara(j));
                    }
                    self.docks.iter().for_each(Dock::fim_da_troca);
                }
                Evento::Tecla(Toque::Numero(n)) => {
                    if let Some(id) = self.estado.numero(n) {
                        self.acao_dock(0, AcaoDock::Clicou(id));
                    }
                }
                Evento::Segundo => self.segundo(),
                Evento::Marcas(m) => {
                    self.estado.marcas = m;
                    dock = true;
                }
                Evento::Musica(m) => {
                    self.docks.iter().for_each(|d| d.musica(m.as_ref()));
                    self.musica = m;
                }
                Evento::VolumeDoApp(id, v) => self.docks.iter().for_each(|d| d.volume_do_app(&id, v)),
                Evento::Lixeira(vazia) => {
                    if self.lixeira_vazia.replace(vazia).is_some_and(|era| era != vazia) {
                        _ = self.pede_icone.send(estado::lixeira());
                    }
                }
                // O id de um apagado volta a ser usado, e pode haver duas perguntas abertas.
                Evento::ApagarEspaco(e) if self.estado.espacos.contains(&e) => {
                    self.estado.apagar_espaco(&e.app().id);
                    self.gravar();
                    dock = true;
                }
                Evento::ApagarEspaco(_) => {}
                Evento::Captura(c) if self.opcoes.mostrar_captura && !doca_janelas::tela_cheia() => self.mostrar_captura(c),
                // Desligada, ou coberta por uma tela cheia, enquanto esta vinha.
                Evento::Captura(_) => {}
                Evento::Atalho(COPIADOS) => self.abrir_copiados(0),
                Evento::Atalho(_) => self.alternar_launchpad(),
                Evento::TelaMudou => tela = true,
                Evento::HoraDeProcurar if self.opcoes.procurar_atualizacao => self.procurar_atualizacao(false),
                Evento::HoraDeProcurar => {}
                // Já há uma a caminho.
                Evento::Procurou(_) if self.atualizacao == Atualizacao::Instalando => {}
                Evento::Procurou(Ok(nova)) => {
                    self.dizer_atualizacao(nova.as_ref().map_or(Atualizacao::EmDia, |n| Atualizacao::Ha(n.versao.to_string())));
                    self.nova = nova;
                }
                Evento::Procurou(Err(e)) => {
                    // Sozinha e sem internet, ela só tenta de novo amanhã.
                    if self.atualizacao == Atualizacao::Procurando {
                        self.dizer_atualizacao(Atualizacao::Falhou(e));
                    }
                }
                Evento::NaoAtualizou(e) => self.dizer_atualizacao(Atualizacao::Falhou(e)),
                Evento::Sair => return false,
            }
        }
        // Um jogo troca a resolução ao entrar: refazer as barras e a área útil nessa hora tira a frente dele.
        // Sair da tela cheia também é um evento, e aí se refaz.
        tela |= self.tela_adiada;
        self.tela_adiada = tela && doca_janelas::tela_cheia();
        if tela && !self.tela_adiada {
            self.gfx.recover();
            if self.monitores != doca_dock::monitores() {
                avisar_erro(self.criar_docks().map_err(|e| e.to_string()));
            }
            self.flutuantes.iter().for_each(Flutuante::acomodar);
            self.acomodar(true);
        }
        if dock {
            *self.grupos.borrow_mut() = self.estado.grupos();
            self.docks.iter().for_each(|d| d.espacos(self.estado.espacos.iter().map(Espaco::app).collect()));
            let itens = self.estado.dock();
            self.docks.iter().for_each(|d| d.itens(itens));
        }
        for a in self.estado.faltam_icones() {
            _ = self.pede_icone.send(a);
        }
        if launchpad && self.launchpad.aberto() {
            self.launchpad.itens(&self.estado.launchpad());
        }
        true
    }

    fn acao_dock(&mut self, i: usize, a: AcaoDock) -> bool {
        if !matches!(a, AcaoDock::Clicou(_) | AcaoDock::NovaJanela(_) | AcaoDock::IrPara(_)) {
            return self.agir_dock(i, a);
        }
        // Primeiro o app: ao fechar, as nossas janelas devolvem a frente a quem a tinha, e com ela iria o direito
        // de chamar outro.
        unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) }
        let fica = self.agir_dock(i, a);
        self.painel.fechar();
        self.copiados.fechar();
        self.launchpad.fechar();
        self.docks.iter().for_each(Dock::fim_da_troca);
        fica
    }

    fn agir_dock(&mut self, i: usize, a: AcaoDock) -> bool {
        // A dock não tira o foco do painel, então ele não percebe o clique.
        if !matches!(
            a,
            AcaoDock::AbrirPainel
                | AcaoDock::AbrirRede
                | AcaoDock::AbrirAvisos
                | AcaoDock::Clicou(_)
                | AcaoDock::NovaJanela(_)
                | AcaoDock::IrPara(_)
                | AcaoDock::Musica(_)
                | AcaoDock::MudarVolume(_)
                | AcaoDock::VolumeDoApp(..)
                | AcaoDock::AlternarMudo
                | AcaoDock::CalarMicrofone(_)
                | AcaoDock::UsarTeclado(_)
                | AcaoDock::PararDeFlutuar(_)
        ) {
            self.painel.fechar();
        }
        // Um grupo não tem janela própria: abre o que está fechado e traz o resto.
        if let AcaoDock::Clicou(id) | AcaoDock::NovaJanela(id) = &a {
            if let Some(nome) = id.strip_prefix(GRUPO) {
                self.docks.iter().for_each(|d| d.abrindo(id));
                for app in self.estado.do_grupo(nome) {
                    match self.estado.clique(&app.id) {
                        Fazer::Abrir(_) => self.abrir(&app.id),
                        Fazer::Ativar(j) | Fazer::Minimizar(j) => doca_janelas::ativar(j),
                        Fazer::Nada => {}
                    }
                }
                return true;
            }
            if let Some(e) = self.estado.espaco(id).cloned() {
                self.remontar(e);
                return true;
            }
        }
        match a {
            AcaoDock::Encaixar(j, onde) => _ = std::thread::spawn(move || doca_janelas::encaixar(j, onde)),
            AcaoDock::Timer(p) => self.pedir_timer(p),
            AcaoDock::Espaco(p) => self.pedir_espaco(p),
            AcaoDock::Clicou(id) => match self.estado.clique(&id) {
                Fazer::Abrir(_) => self.abrir(&id),
                Fazer::Ativar(j) => doca_janelas::ativar(j),
                Fazer::Minimizar(j) => doca_janelas::minimizar(j),
                Fazer::Nada => {}
            },
            AcaoDock::NovaJanela(id) => self.abrir(&id),
            AcaoDock::IrPara(j) => doca_janelas::ativar(j),
            AcaoDock::FecharJanela(j) => doca_janelas::fechar(j),
            AcaoDock::FecharJanelas(id) => self.estado.janelas_de(&id).into_iter().for_each(doca_janelas::fechar),
            AcaoDock::Fixar(id) => self.estado.fixar(&id),
            AcaoDock::Desafixar(id) => self.estado.desafixar(&id),
            AcaoDock::ComoAdministrador(id) => self.acao_launchpad(AcaoLaunchpad::ComoAdministrador(id)),
            AcaoDock::MostrarPasta(id) => self.acao_launchpad(AcaoLaunchpad::MostrarPasta(id)),
            AcaoDock::Desinstalar(id) => self.acao_launchpad(AcaoLaunchpad::Desinstalar(id)),
            AcaoDock::AbrirConfiguracao(uri) => endereco(uri),
            AcaoDock::Energia(e) => em_outra_thread(move || energia::fazer(e)),
            AcaoDock::ForcarFechar(id) => {
                let (nome, janelas) = (self.estado.app(&id).map(|a| a.nome).unwrap_or_default(), self.estado.janelas_de(&id));
                em_outra_thread(move || {
                    let falha = |e| falhou(&tf("Não deu para fechar {}: {}", &[&nome, &e]));
                    let alvos = janelas.into_iter().filter_map(|j| doca_janelas::alvo(j).transpose()).collect::<std::result::Result<Vec<_>, String>>().map_err(falha)?;
                    if !confirma(&tf("Forçar o fechamento de {}?\nO que não foi salvo se perde.", &[&nome])) {
                        return Ok(());
                    }
                    alvos.iter().try_for_each(|a| a.encerrar()).map_err(falha)
                });
            }
            AcaoDock::AbrirRecente(id, r) => _ = self.estado.app(&id).map(|a| em_outra_thread(move || doca_apps::abrir_recente(&a, &r).map_err(|e| falhou(&e)))),
            AcaoDock::AbrirTarefa(t) => em_outra_thread(move || doca_apps::abrir_tarefa(&t).map_err(|e| falhou(&e))),
            AcaoDock::LevarJanela(j, x, y) => _ = std::thread::spawn(move || doca_janelas::levar_para(j, x, y)),
            AcaoDock::Flutuar(j) => {
                self.flutuantes.retain(|f| f.janela() != j);
                let ocupados: Vec<_> = self.flutuantes.iter().map(Flutuante::lugar).collect();
                self.flutuantes.extend(self.docks.get(i).and_then(|d| d.flutuar(j, &ocupados)));
            }
            AcaoDock::PararDeFlutuar(j) => self.flutuantes.retain(|f| f.janela() != j),
            AcaoDock::UsarTeclado(id) => doca_status::usar_teclado(id),
            AcaoDock::CalarMicrofone(sim) => _ = self.age.send(Controle::CalarMicrofones(sim)),
            AcaoDock::Pesos(p) => self.pedir_peso(p),
            AcaoDock::Soltou(id, arquivos) => {
                let Some(app) = self.estado.app(&id) else { return true };
                let f = self.fila.clone();
                em_outra_thread(move || {
                    let r = doca_apps::soltar(&app, &arquivos).map_err(|e| falhou(&e));
                    f.por(Evento::Lixeira(doca_apps::lixeira_vazia()));
                    r
                });
            }
            AcaoDock::FixarPasta(p) => {
                let app = App::de_pasta(&p);
                if !self.estado.fixado(&app.id) {
                    self.estado.fixados.push(app);
                }
            }
            AcaoDock::AlternarLixeira => self.estado.alternar(estado::lixeira()),
            AcaoDock::AlternarDownloads => _ = doca_apps::downloads().map(|p| self.estado.alternar(App::de_pasta(&p))),
            AcaoDock::EsvaziarLixeira => {
                let f = self.fila.clone();
                em_outra_thread(move || {
                    let r = doca_apps::esvaziar_lixeira();
                    f.por(Evento::Lixeira(doca_apps::lixeira_vazia()));
                    r
                });
            }
            AcaoDock::AreaDeTrabalho => _ = std::thread::spawn(doca_janelas::area_de_trabalho),
            AcaoDock::Musica(c) => _ = self.age.send(c),
            AcaoDock::Reordenou(ids) => self.estado.reordenar(&ids),
            AcaoDock::AbrirLaunchpad => self.alternar_launchpad(),
            AcaoDock::AbrirRede => {
                if self.painel.aberto() != Some(Aba::Controles) {
                    self.alternar_painel(i, Aba::Controles);
                    if self.painel.aberto().is_some() {
                        self.painel.mostrar_wifi();
                    }
                } else if !self.painel.mostrar_wifi() {
                    self.painel.fechar();
                }
            }
            AcaoDock::AbrirPainel => self.alternar_painel(i, Aba::Controles),
            AcaoDock::AbrirAvisos => self.alternar_painel(i, Aba::Avisos),
            AcaoDock::AbrirCopiados => self.abrir_copiados(i),
            AcaoDock::AbrirTarefas => em_outra_thread(|| doca_apps::abrir(&gerenciador_de_tarefas())),
            AcaoDock::MudarVolume(v) => _ = self.age.send(Controle::Volume(v)),
            AcaoDock::VolumeDoApp(id, passos) => _ = self.gira.send(volume::Giro { nomes: self.estado.nomes(&id), id, passos }),
            AcaoDock::AlternarMudo => _ = self.age.send(Controle::AlternarMudo),
            AcaoDock::Opcoes(o) => {
                self.aplicar(o);
                self.gravar();
            }
            AcaoDock::ProcurarAtualizacao => self.procurar_atualizacao(true),
            AcaoDock::Atualizar => self.atualizar(),
            AcaoDock::AbrirPagina(p) => em_outra_thread(move || doca_apps::abrir_pagina(p)),
            AcaoDock::Sair => return false,
        }
        true
    }

    fn mostrar_status(&mut self, mut s: Status) {
        // O nome que a pessoa conhece é o do Launchpad.
        for q in s.camera.iter_mut().chain(s.microfone.iter_mut().flat_map(|m| m.quem.iter_mut())) {
            if let Some(a) = self.estado.instalados.iter().find(|a| e_dele(a, &q.id)) {
                q.nome = a.nome.clone();
            }
        }
        self.docks.iter().for_each(|d| d.status(&s));
        self.status = s;
    }

    fn pedir_peso(&mut self, p: PedidoPeso) {
        match p {
            PedidoPeso::Abriu => {
                let f = self.fila.clone();
                let nomes = self.estado.instalados.iter().filter_map(|a| Some((a.exe.as_ref()?.to_string_lossy().to_lowercase(), a.nome.clone()))).collect();
                self.pesos = Some(pesos::vigiar(nomes, move |p| f.por(Evento::Pesos(p))));
            }
            PedidoPeso::Fechou => self.pesos = None,
            PedidoPeso::Acalmar(exe, sim) => {
                let vigia = self.pesos.clone();
                std::thread::spawn(move || {
                    pesos::acalmar(&exe, sim);
                    _ = vigia.as_ref().map(pesos::Vigia::agora);
                });
            }
            PedidoPeso::Fechar(exe) => {
                let janelas = self.estado.janelas_do_exe(&exe);
                if !janelas.is_empty() {
                    return janelas.into_iter().for_each(doca_janelas::fechar);
                }
                em_outra_thread(move || {
                    let nome = doca_apps::nome(exe.as_ref());
                    // Os processos de agora: depois da pergunta os números poderiam ser de outros.
                    let alvos = pesos::processos_de(&exe);
                    if !confirma(&tf("{} não tem janela aberta. Encerrar mesmo assim?\nO que não foi salvo se perde.", &[&nome])) {
                        return Ok(());
                    }
                    pesos::encerrar(alvos).map_err(|e| falhou(&tf("Não deu para fechar {}: {}", &[&nome, &e])))
                });
            }
        }
    }

    fn acao_launchpad(&mut self, a: AcaoLaunchpad) {
        match a {
            AcaoLaunchpad::Abrir(id) => self.abrir(&id),
            AcaoLaunchpad::Fixar(id) => self.estado.fixar(&id),
            AcaoLaunchpad::Desafixar(id) => self.estado.desafixar(&id),
            AcaoLaunchpad::ComoAdministrador(id) => _ = self.estado.app(&id).map(|a| em_outra_thread(move || doca_apps::abrir_como_administrador(&a).map_err(|e| falhou(&e)))),
            AcaoLaunchpad::MostrarPasta(id) => _ = self.estado.app(&id).map(|a| em_outra_thread(move || doca_apps::mostrar_pasta(&a))),
            AcaoLaunchpad::Desinstalar(id) => _ = self.estado.app(&id).map(|a| em_outra_thread(move || desinstalar(&a))),
            AcaoLaunchpad::FixarGrupo(nome) => {
                let app = App::de_grupo(&nome);
                if !self.estado.fixado(&app.id) {
                    self.estado.fixados.push(app);
                }
            }
            AcaoLaunchpad::Pastas(p) => {
                self.estado.trocar_pastas(p);
                self.gravar();
            }
            AcaoLaunchpad::Buscar(texto) => self.buscar(texto),
            AcaoLaunchpad::AbrirAchado(a) if a.tipo == TipoAchado::Timer => {
                if a.id == "timer:pomodoro" {
                    self.pedir_timer(PedidoTimer::Pomodoro);
                } else if let Some(s) = a.id.strip_prefix("timer:").and_then(|s| s.parse().ok()) {
                    self.pedir_timer(PedidoTimer::Comecar(s));
                }
            }
            AcaoLaunchpad::AbrirAchado(a) => em_outra_thread(move || doca_busca::abrir(&a)),
            AcaoLaunchpad::Fechou => _ = self.busca.fetch_add(1, Ordering::Relaxed),
        }
    }

    fn acao_painel(&mut self, a: AcaoPainel) {
        match a {
            AcaoPainel::Controle(c) => _ = self.age.send(c),
            AcaoPainel::Bandeja(id, botao, x, y) => _ = self.bandeja.as_ref().map(|b| b.clicar(&id, botao, x, y)),
            AcaoPainel::AbrirAviso(a) => {
                _ = self.avisos.as_ref().map(|v| v.tirar(a.id));
                em_outra_thread(move || doca_apps::abrir(&App { id: a.app, nome: a.nome, exe: None }));
            }
            AcaoPainel::TirarAviso(id) => _ = self.avisos.as_ref().map(|v| v.tirar(id)),
            AcaoPainel::LimparAvisos => _ = self.avisos.as_ref().map(Avisos::limpar),
            AcaoPainel::AbrirConfiguracao(uri) => endereco(uri),
            AcaoPainel::Fechou => {
                self.painel_fechou = Some(Instant::now());
                // Cada um espera a própria thread acabar; a interface não.
                let (c, a) = (self.controles.take(), self.avisos.take());
                std::thread::spawn(move || drop((c, a)));
            }
        }
    }

    fn alternar_painel(&mut self, i: usize, aba: Aba) {
        if self.painel.aberto() == Some(aba) {
            return self.painel.fechar();
        }
        if self.painel_fechou.take().is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        let Some((direita, borda, desce)) = self.docks.get(i).map(Dock::canto) else { return };
        self.painel.abrir(aba, (direita, if desce { borda + FOLGA } else { borda - FOLGA }, desce));
        if self.controles.is_none() {
            let f = self.fila.clone();
            self.controles = Some(doca_controles::vigiar(move |c| f.por(Evento::Controles(c))));
            let f = self.fila.clone();
            std::thread::spawn(move || f.por(Evento::Controles(doca_controles::ler())));
            // A primeira vez pode esperar a pessoa responder ao pedido do Windows.
            let f = self.fila.clone();
            std::thread::spawn(move || {
                let g = f.clone();
                f.por(Evento::LeitorDeAvisos(Avisos::novo(move |a| g.por(Evento::Avisos(a)))));
            });
        }
    }

    fn abrir_copiados(&self, i: usize) {
        if self.copiados.aberto() {
            self.copiados.fechar();
        } else if let Some(d) = self.docks.get(i) {
            self.copiados.abrir(d.topo() - FOLGA);
            d.por_cima();
        }
    }

    /// Na dock do monitor em que a pessoa está.
    fn mostrar_captura(&self, c: Captura) {
        let mut p = POINT::default();
        let monitor = unsafe {
            _ = GetCursorPos(&mut p);
            MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST).0 as isize
        };
        self.docks.iter().for_each(Dock::sem_captura);
        let i = self.monitores.iter().position(|m| *m == monitor).unwrap_or(0);
        _ = self.docks.get(i).map(|d| d.captura(c));
    }

    fn buscar(&self, texto: String) {
        let vez = self.busca.fetch_add(1, Ordering::Relaxed) + 1;
        if texto.is_empty() {
            return;
        }
        let (busca, fila) = (self.busca.clone(), self.fila.clone());
        std::thread::spawn(move || {
            let ainda = || busca.load(Ordering::Relaxed) == vez;
            // Quem digita rápido não paga uma busca por letra.
            std::thread::sleep(Duration::from_millis(60));
            if ainda() {
                let achados = doca_busca::buscar(&texto, &ainda);
                if ainda() {
                    fila.por(Evento::Achados(texto, achados));
                }
            }
        });
    }

    fn abrir(&self, id: &str) {
        let Some(app) = self.estado.app(id) else { return };
        self.docks.iter().for_each(|d| d.abrindo(id));
        em_outra_thread(move || doca_apps::abrir(&app));
    }

    /// Alguma das barras está sempre à vista na borda da tela.
    fn fica_na_borda(&self) -> bool {
        let o = &self.opcoes;
        let do_relogio = if o.juncao == Juncao::Nenhuma { o.relogio_linha } else { o.linha };
        [(o.modo(false), o.linha), (o.modo(true), do_relogio)].iter().any(|(r, l)| *r != Recolher::Esconder && *l == 0)
    }

    /// Uma tecla do Alt+Tab: a primeira o abre.
    fn trocar(&mut self, vk: u16, shift: bool) {
        let Some(d) = self.docks.first() else { return };
        if d.trocando() {
            return d.tecla_da_troca(vk, shift);
        }
        if vk == VK_TAB.0 {
            let (janelas, inicio) = self.estado.para_trocar(&doca_janelas::em_ordem());
            let ultima = janelas.len().saturating_sub(1);
            d.trocar(janelas, if shift { ultima } else { inicio });
        }
    }

    fn alternar_launchpad(&mut self) {
        if self.launchpad.aberto() {
            return self.launchpad.fechar();
        }
        self.launchpad.itens(&self.estado.launchpad());
        // Levada para cima, a dock ficaria no meio da grade.
        let alta = self.docks.first().filter(|_| self.fica_na_borda()).map_or(0, Dock::altura);
        self.launchpad.abrir(match self.opcoes.lado {
            Lado::Embaixo => (alta, 0),
            Lado::Cima => (0, alta),
            _ => (0, 0),
        });
        if self.opcoes.linha == 0 {
            self.docks.iter().for_each(Dock::por_cima);
        }
        self.listar_apps();
    }

    fn pedir_timer(&mut self, p: PedidoTimer) {
        let agora = Instant::now();
        match p {
            PedidoTimer::Comecar(s) => self.timer = Some(timer::Contagem::nova(s, agora)),
            PedidoTimer::Pomodoro => self.timer = Some(timer::Contagem::pomodoro(agora)),
            PedidoTimer::PausarContinuar => _ = self.timer.as_mut().map(|t| t.pausar_continuar(agora)),
            PedidoTimer::Parar => self.timer = None,
        }
        self.mostrar_timer();
    }
    fn segundo(&mut self) {
        if self.timer.as_mut().is_some_and(|t| t.passo(Instant::now())) {
            unsafe { _ = MessageBeep(MB_ICONWARNING) }
        }
        self.mostrar_timer();
    }
    fn mostrar_timer(&mut self) {
        let t = self.timer.as_ref().map(|t| t.ver(Instant::now()));
        self.docks.iter().for_each(|d| d.timer(t));
        if !self.timer.as_ref().is_some_and(timer::Contagem::contando) {
            self.pulso = None;
        } else if self.pulso.is_none() {
            let vive = Arc::new(());
            let (olha, f) = (Arc::downgrade(&vive), self.fila.clone());
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(1));
                if olha.strong_count() == 0 {
                    break;
                }
                f.por(Evento::Segundo);
            });
            self.pulso = Some(vive);
        }
    }

    /// Num jogo ou vídeo em tela cheia a dock some, e o que ela mostra não precisa ser lido. Com outro monitor,
    /// a de lá continua à vista.
    fn vigiar_ou_nao(&mut self) {
        let precisa = !self.cheia || self.docks.len() > 1;
        if precisa == self.vigia_status.is_some() {
            return;
        }
        if !precisa {
            // Cada um espera a própria thread acabar; a interface não.
            let v = (self.vigia_status.take(), self.vigia_musica.take());
            std::thread::spawn(move || drop(v));
            return;
        }
        let f = self.fila.clone();
        self.vigia_status = Some(doca_status::vigiar(move |s| f.por(Evento::Status(com_nomes(s)))));
        let f = self.fila.clone();
        self.vigia_musica = Some(doca_controles::vigiar_musica(move |m| f.por(Evento::Musica(m))));
        // O vigia só fala quando algo muda, e o que está à mostra pode ser de antes do jogo.
        let f = self.fila.clone();
        std::thread::spawn(move || f.por(Evento::Status(com_nomes(doca_status::ler()))));
    }

    /// Só importa com ela na dock. shortcut: o ícone só se atualiza quando alguma janela muda; ouvir as mudanças
    /// do shell se isso incomodar.
    fn ver_lixeira(&mut self) {
        if !self.estado.fixado(LIXEIRA) || self.viu_lixeira.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return;
        }
        self.viu_lixeira = Some(Instant::now());
        let f = self.fila.clone();
        std::thread::spawn(move || f.por(Evento::Lixeira(doca_apps::lixeira_vazia())));
    }

    fn listar_apps(&self) {
        let fila = self.fila.clone();
        std::thread::spawn(move || fila.por(Evento::Apps(doca_apps::listar())));
    }

    fn aplicar(&mut self, novas: Opcoes) {
        let antes = std::mem::replace(&mut self.opcoes, novas);
        let outra_lingua = novas.idioma != antes.idioma;
        if outra_lingua {
            doca_idioma::definir(novas.idioma);
            self.gfx.shared.set_locale(doca_idioma::etiqueta());
        }
        // O nome vem gravado, da língua em que ela foi fixada.
        self.estado.fixados.iter_mut().filter(|a| a.lixeira()).for_each(|a| *a = estado::lixeira());
        // Também na primeira vez, e se alguém tirou da lista por fora sem desligar aqui.
        if novas.iniciar_com_windows != antes.iniciar_com_windows || (novas.iniciar_com_windows && inicio::instalada()) {
            avisar_erro(inicio::ligar(novas.iniciar_com_windows));
        }
        self.copiados.guardar(novas.guardar_copiados);
        let f = self.fila.clone();
        self.copiados.capturar(novas.mostrar_captura.then(|| Rc::new(move |c| longe_da_tela_cheia(f.clone(), c)) as _));
        let quais = |o: &Opcoes| (o.tecla_windows, o.alt_tab);
        if quais(&novas) == (false, false) {
            self.tecla = None;
        } else if self.tecla.is_none() || quais(&novas) != quais(&antes) {
            // O gancho velho sai antes, ou os dois tratariam a mesma tecla.
            self.tecla = None;
            let f = self.fila.clone();
            self.tecla = doca_teclas::vigiar(novas.tecla_windows, novas.alt_tab, move |t| f.por(Evento::Tecla(t))).map_err(|e| eprintln!("doca: {e}")).ok();
        }
        if novas.no_lugar_da_barra != self.escondendo {
            self.tomar_o_lugar(novas.no_lugar_da_barra);
        }
        self.docks.iter().for_each(|d| d.opcoes(&self.opcoes));
        self.acomodar(outra_lingua);
        if outra_lingua {
            // A data também muda.
            self.mostrar_status(com_nomes(doca_status::ler()));
        }
    }

    fn tomar_o_lugar(&mut self, sim: bool) {
        if sim {
            // Sem guarda não se esconde nada.
            match doca_barra::iniciar_guarda().and_then(|()| doca_barra::esconder()) {
                Ok(()) => {
                    self.escondendo = true;
                    self.alivio = Some(alivio::comecar());
                    self.vigia_da_barra = Some(doca_barra::vigiar());
                    let f = self.fila.clone();
                    let g = self.fila.clone();
                    self.bandeja = Bandeja::nova(move |v| f.por(Evento::Bandeja(v)), move |m| g.por(Evento::Marcas(m))).map_err(|e| eprintln!("doca: {e}")).ok();
                    return;
                }
                Err(e) => eprintln!("doca: {e}"),
            }
        }
        self.escondendo = false;
        self.opcoes.no_lugar_da_barra = false;
        self.bandeja = None;
        self.estado.marcas.clear();
        self.alivio = None;
        // Antes de devolver, ou ela seria escondida outra vez.
        self.vigia_da_barra = None;
        self.painel.bandeja(&[]);
        self.docks.iter().for_each(|d| doca_barra::liberar(d.janela()));
        doca_barra::restaurar();
    }

    fn dizer_atualizacao(&mut self, a: Atualizacao) {
        self.docks.iter().for_each(|d| d.atualizacao(&a));
        self.atualizacao = a;
    }

    fn procurar_atualizacao(&mut self, a_pedido: bool) {
        if matches!(self.atualizacao, Atualizacao::Procurando | Atualizacao::Instalando) {
            return;
        }
        if a_pedido {
            self.dizer_atualizacao(Atualizacao::Procurando);
        }
        let f = self.fila.clone();
        std::thread::spawn(move || f.por(Evento::Procurou(doca_atualizacao::procurar(env!("CARGO_PKG_VERSION")))));
    }

    /// Só a pedido da pessoa.
    fn atualizar(&mut self) {
        let Some(nova) = self.nova.take() else { return };
        self.dizer_atualizacao(Atualizacao::Instalando);
        let f = self.fila.clone();
        std::thread::spawn(move || {
            if let Err(e) = nova.baixar(&pasta_da_atualizacao()).and_then(|i| i.instalar()) {
                f.por(Evento::NaoAtualizou(e.clone()));
                falhou(&e);
            }
        });
    }

    fn criar_docks(&mut self) -> Result<()> {
        let monitores = doca_dock::monitores();
        // Entre um monitor sair e outro entrar pode não haver nenhum; o próximo aviso chega em seguida.
        if monitores.is_empty() {
            return Ok(());
        }
        self.docks.iter().for_each(|d| doca_barra::liberar(d.janela()));
        self.monitores = monitores;
        self.docks.clear();
        for (i, &m) in self.monitores.iter().enumerate() {
            let f = self.fila.clone();
            let dock = Dock::no_monitor(&self.gfx, m, Rc::new(move |a| f.por(Evento::Dock(i, a))))?;
            dock.opcoes(&self.opcoes);
            dock.titulos(&self.titulos);
            dock.status(&self.status);
            dock.musica(self.musica.as_ref());
            dock.atualizacao(&self.atualizacao);
            dock.timer(self.timer.as_ref().map(|t| t.ver(Instant::now())));
            let grupos = self.grupos.clone();
            dock.do_app(move |a| match a.grupo() {
                Some(n) => DoApp { recentes: grupos.borrow().get(n).cloned().unwrap_or_default(), tarefas: vec![] },
                None if a.espaco() => DoApp::default(),
                None => do_app(a),
            });
            dock.espacos(self.estado.espacos.iter().map(Espaco::app).collect());
            dock.itens(self.estado.dock());
            self.docks.push(dock);
        }
        self.docks[0].mostrar(!self.cheia);
        Ok(())
    }

    /// O lugar de cada dock; com `refaz`, também as medidas e a pintura, depois de criar ou de a tela mudar.
    fn acomodar(&self, refaz: bool) {
        if refaz && self.escondendo {
            // De novo: o Explorer cria barras visíveis quando reinicia ou ganha um monitor.
            avisar_erro(doca_barra::esconder());
        }
        for (d, &m) in self.docks.iter().zip(&self.monitores) {
            let reserva = self.escondendo && self.fica_na_borda() && !self.opcoes.janelas_por_baixo;
            if !reserva {
                doca_barra::liberar(d.janela());
            }
            d.folga(if self.escondendo || self.opcoes.lado != Lado::Embaixo { 0 } else { barra_real(m) });
            if refaz {
                d.refazer();
            }
            if reserva {
                doca_barra::reservar(d.janela(), self.opcoes.lado, d.altura());
            }
        }
        if !refaz {
            return;
        }
        self.launchpad.refazer();
        self.painel.refazer();
        self.copiados.refazer();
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
            avisar_erro(
                config::gravar(a, &Config { fixados: self.estado.fixados.clone(), opcoes: self.opcoes, pastas: self.estado.pastas.clone(), espacos: self.estado.espacos.clone() })
                    .map_err(|e| e.to_string()),
            );
        }
    }
}

/// Só entrega a captura quando não há tela cheia. O recorte do Windows também cobre a tela e ainda pode estar saindo
/// dela; um jogo ou um vídeo continua, e aí a imagem é apagada.
fn longe_da_tela_cheia(f: Fila, c: Captura) {
    std::thread::spawn(move || {
        for _ in 0..15 {
            if !doca_janelas::tela_cheia() {
                return f.por(Evento::Captura(c));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    });
}

/// Quem arrasta um controle manda valores mais rápido do que o Windows os aplica: só o mais novo interessa.
fn so_os_ultimos(cs: Vec<Controle>) -> Vec<Controle> {
    let mesmo = |a: &Controle, b: &Controle| match (a, b) {
        (Controle::Volume(_), Controle::Volume(_)) | (Controle::Microfone(_), Controle::Microfone(_)) | (Controle::Brilho(_), Controle::Brilho(_)) | (Controle::IrPara(_), Controle::IrPara(_)) => true,
        (Controle::VolumePrograma(x, _), Controle::VolumePrograma(y, _)) => x == y,
        _ => false,
    };
    let mut v: Vec<Controle> = vec![];
    for c in cs {
        if v.last().is_some_and(|u| mesmo(u, &c)) {
            v.pop();
        }
        v.push(c);
    }
    v
}

/// Entre a ilha e o que abre acima dela, em pixels físicos.
const FOLGA: i32 = 10;

fn pasta_da_atualizacao() -> std::path::PathBuf {
    config::caminho().map_or_else(|| std::env::temp_dir().join("Doca-atualizacao"), |a| a.with_file_name("atualizacao"))
}

fn gerenciador_de_tarefas() -> App {
    let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\Taskmgr.exe");
    App { id: exe.to_string_lossy().into_owned(), nome: t("Gerenciador de Tarefas").into(), exe: Some(exe) }
}

/// Um programa lento para abrir seguraria a dock.
fn em_outra_thread(f: impl FnOnce() -> std::result::Result<(), String> + Send + 'static) {
    std::thread::spawn(move || avisar_erro(f()));
}

fn avisar_erro(r: std::result::Result<(), String>) {
    if let Err(e) = r {
        eprintln!("doca: {e}");
    }
}
/// Diz à pessoa o que não deu certo num pedido dela.
fn falhou(texto: &str) -> String {
    unsafe { MessageBoxW(None, &HSTRING::from(texto), w!("Doca"), MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND) };
    texto.into()
}

/// Para o menu, que espera por isto: o que demorar fica de fora.
fn do_app(app: &App) -> DoApp {
    let ate = Instant::now() + Duration::from_millis(200);
    let (envia, tarefas) = channel();
    let a = app.clone();
    std::thread::spawn(move || envia.send(doca_apps::tarefas(&a, 8)));
    let (envia, recentes) = channel();
    let a = app.clone();
    std::thread::spawn(move || envia.send(doca_apps::recentes(&a, if a.pasta().is_some() { 15 } else { 8 })));
    let resta = || ate.saturating_duration_since(Instant::now());
    DoApp { recentes: recentes.recv_timeout(resta()).unwrap_or_default(), tarefas: tarefas.recv_timeout(resta()).unwrap_or_default() }
}

/// O id de quem usa o microfone é o executável ou, da Loja, a família do pacote.
fn e_dele(a: &App, id: &str) -> bool {
    a.exe.as_ref().is_some_and(|e| e.as_os_str().eq_ignore_ascii_case(id)) || a.id.split_once('!').is_some_and(|(familia, _)| familia.eq_ignore_ascii_case(id))
}

/// Lê o nome no arquivo do programa: chamar fora da thread da interface.
fn com_nomes(mut s: Status) -> Status {
    for q in s.camera.iter_mut().chain(s.microfone.iter_mut().flat_map(|m| m.quem.iter_mut())) {
        if q.id.contains('\\') {
            q.nome = doca_apps::nome(q.id.as_ref());
        }
    }
    s
}

/// `false` se a pessoa desistiu. O botão marcado é o Não.
fn confirma(texto: &str) -> bool {
    let estilo = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, &HSTRING::from(texto), w!("Doca"), estilo) == IDYES }
}

/// Abre o desinstalador do próprio programa; sem achar um só que seja dele, a lista do Windows.
fn desinstalar(app: &App) -> std::result::Result<(), String> {
    match doca_apps::desinstalador(app) {
        Desinstalador::Programa { nome, comando } => {
            if !confirma(&tf("Desinstalar {}?", &[&nome])) {
                return Ok(());
            }
            doca_apps::executar_desinstalador(&comando)
        }
        Desinstalador::Pagina(uri) => doca_apps::abrir_endereco(&uri),
    }
}

fn endereco(uri: &'static str) {
    em_outra_thread(move || doca_apps::abrir_endereco(uri));
}

/// Quanto a barra do Windows ocupa embaixo do monitor.
fn barra_real(monitor: isize) -> i32 {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if !GetMonitorInfoW(HMONITOR(monitor as _), &mut m).as_bool() {
            return 0;
        }
    }
    m.rcMonitor.bottom - m.rcWork.bottom
}

fn criar_central() -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let classe = WNDCLASSW { lpfnWndProc: Some(central), hInstance: inst.into(), lpszClassName: CENTRAL, ..Default::default() };
        RegisterClassW(&classe);
        // De topo e escondida, não de mensagens: só assim recebe os avisos gerais do sistema.
        CreateWindowExW(WS_EX_TOOLWINDOW, CENTRAL, w!("Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
    }
}

fn rodar(ao_lado: bool, segundos: Option<u32>, nao_atualizou: bool) -> Result<()> {
    unsafe {
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _unica = CreateMutexW(None, false, w!("Local\\DocaUnica"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        if nao_atualizou {
            std::thread::spawn(|| falhou(t("A atualização não terminou. A Doca continua na versão de antes.")));
        }
        // Sobrou de uma vez em que nem o guarda conseguiu devolver.
        doca_barra::restaurar();

        let _despachante =
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let hwnd = criar_central()?;
        let (envia, recebe) = channel();
        let fila = Fila { envia, janela: hwnd.0 as Janela };
        FILA.with(|f| _ = f.set((fila.clone(), RegisterWindowMessageW(w!("TaskbarCreated")))));

        let arquivo = config::caminho();
        let lida = arquivo.as_deref().and_then(config::ler);
        let primeira_vez = lida.is_none();
        let Config { fixados, mut opcoes, pastas, espacos } = lida.unwrap_or_default();
        doca_idioma::definir(opcoes.idioma);
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(doca_idioma::etiqueta());
        let (f, g) = (fila.clone(), fila.clone());
        let launchpad = Launchpad::novo(&gfx, Rc::new(move |a| f.por(Evento::Launchpad(a))))?;
        let painel = Painel::novo(&gfx, Rc::new(move |a| g.por(Evento::Painel(a))))?;
        let copiados = Copiados::novo(&gfx)?;

        let (pede_icone, pedidos) = channel::<App>();
        let (age, controles) = channel::<Controle>();
        let f = fila.clone();
        std::thread::spawn(move || {
            while let Ok(c) = controles.recv() {
                for c in so_os_ultimos(std::iter::once(c).chain(controles.try_iter()).collect()) {
                    let calar = matches!(c, Controle::CalarMicrofones(_));
                    doca_controles::agir(c);
                    // Só depois de lido de volta: a barra não pode dizer que calou sem ter calado.
                    if calar {
                        f.por(Evento::Status(com_nomes(doca_status::ler())));
                    }
                }
            }
        });
        let f = fila.clone();
        let gira = volume::comecar(move |id, v| f.por(Evento::VolumeDoApp(id, v)));
        let f = fila.clone();
        let pasta = arquivo.as_ref().map_or_else(|| std::env::temp_dir().join("Doca"), |a| a.with_file_name("icones"));
        std::thread::spawn(move || pedidos.iter().for_each(|a| f.por(Evento::Icone(a.id.clone(), icones::obter(&pasta, &a, LADO, doca_apps::icone)))));

        opcoes.no_lugar_da_barra &= !ao_lado;
        opcoes.encostar();
        let mut estado = Estado::default();
        estado.fixados = fixados;
        estado.pastas = pastas;
        estado.trazer_espacos(espacos);
        estado.janelas(doca_janelas::listar());
        let mut doca = Doca {
            fila: fila.clone(),
            estado,
            docks: vec![],
            monitores: vec![],
            flutuantes: vec![],
            pesos: None,
            launchpad,
            painel,
            copiados,
            gfx,
            pede_icone,
            grupos: Grupos::default(),
            timer: None,
            pulso: None,
            vigia_status: None,
            vigia_musica: None,
            musica: None,
            lixeira_vazia: None,
            viu_lixeira: None,
            age,
            gira,
            // Ao lado é só para experimentar: não muda o que foi escolhido.
            arquivo: arquivo.filter(|_| !ao_lado),
            primeira_vez,
            escondendo: false,
            // `aplicar` só mexe no registro quando a opção muda, e aqui ela só foi lida.
            opcoes,
            status: doca_status::ler(),
            titulos: vec![],
            cheia: doca_janelas::tela_cheia(),
            tela_adiada: false,
            busca: Arc::default(),
            painel_fechou: None,
            tecla: None,
            bandeja: None,
            alivio: None,
            vigia_da_barra: None,
            controles: None,
            avisos: None,
            atualizacao: Atualizacao::default(),
            nova: None,
            remontando: Arc::default(),
        };
        let atalho = |id, m: HOT_KEY_MODIFIERS, t: VIRTUAL_KEY| RegisterHotKey(Some(hwnd), id, m | MOD_NOREPEAT, t.0 as u32).is_ok();
        // O primeiro costuma ser do aplicativo do Claude; vale o que estiver livre.
        if !atalho(LAUNCHPAD, MOD_CONTROL | MOD_ALT, VK_SPACE) && !atalho(LAUNCHPAD, MOD_WIN | MOD_ALT, VK_SPACE) {
            eprintln!("doca: Ctrl+Alt+Espaço e Win+Alt+Espaço já são de outros programas");
        }
        // Sem este, a tecla Windows não abriria nada: melhor deixá-la com o Windows.
        if !atalho(TECLA_WINDOWS, MOD_WIN, doca_teclas::TECLA) {
            opcoes.tecla_windows = false;
            eprintln!("doca: a tecla Windows ficou com o Windows");
        }
        if !atalho(COPIADOS, MOD_WIN | MOD_ALT, VK_V) {
            eprintln!("doca: Win+Alt+V já é de outro programa");
        }
        doca.criar_docks()?;
        doca.launchpad.pastas(&doca.estado.pastas);
        doca.aplicar(opcoes);
        doca.acomodar(true);
        doca.tratar(vec![Evento::Janelas(doca_janelas::listar(), doca.cheia)]);
        doca.listar_apps();

        let f = fila.clone();
        let _janelas = doca_janelas::vigiar(move || f.por(Evento::Janelas(doca_janelas::listar(), doca_janelas::tela_cheia())));
        if inicio::instalada() {
            let f = fila.clone();
            std::thread::spawn(move || {
                // O instalador da última vez. Se ele ainda não acabou, fica para a próxima.
                _ = std::fs::remove_dir_all(pasta_da_atualizacao());
                // Logo depois de ligar o computador ainda pode não haver rede.
                std::thread::sleep(Duration::from_secs(60));
                loop {
                    f.por(Evento::HoraDeProcurar);
                    std::thread::sleep(Duration::from_secs(24 * 3600));
                }
            });
        }
        if let Some(s) = segundos {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(s as u64));
                fila.por(Evento::Sair);
            });
        }

        laco(&mut doca, &recebe);

        doca.tomar_o_lugar(false);
        pesos::soltar_todos();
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
    doca_idioma::definir(Idioma::Windows);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let depois = |nome: &str| args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1)?.parse::<u32>().ok());
    if args.iter().any(|a| a == "--guarda") {
        return depois("--guarda").map_or_else(doca_barra::restaurar, doca_barra::guardar);
    }
    if args.iter().any(|a| a == "--restaurar") {
        return doca_barra::restaurar();
    }
    let pedidos: [(&str, fn() -> std::result::Result<(), String>); 3] = [("--instalar", inicio::instalar), ("--sair", inicio::sair), ("--desinstalar", inicio::desinstalar)];
    if let Some((_, fazer)) = pedidos.iter().find(|(nome, _)| args.iter().any(|a| a == nome)) {
        let r = fazer();
        let codigo = i32::from(r.is_err());
        avisar_erro(r);
        // O instalador lê o código para saber se pode mexer nos arquivos.
        std::process::exit(codigo);
    }
    if let Err(e) = rodar(args.iter().any(|a| a == "--ao-lado"), depois("--segundos"), args.iter().any(|a| a == "--nao-atualizou")) {
        doca_barra::restaurar();
        eprintln!("doca: {e}");
        let texto = HSTRING::from(tf("A Doca não conseguiu iniciar.\n{}", &[&e]));
        unsafe { MessageBoxW(None, &texto, w!("Doca"), MB_ICONERROR) };
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn arrastar_so_aplica_o_ultimo_e_guarda_a_ordem() {
        use Controle::*;
        let p = |i: &str, v| VolumePrograma(i.into(), v);
        let r = so_os_ultimos(vec![Volume(0.1), Volume(0.2), AlternarMudo, AlternarMudo, Volume(0.3), Microfone(0.4), Microfone(0.9), p("a", 0.1), p("b", 0.1), p("b", 0.2)]);
        assert_eq!(r, [Volume(0.2), AlternarMudo, AlternarMudo, Volume(0.3), Microfone(0.9), p("a", 0.1), p("b", 0.2)]);
    }
}
