use super::*;
use std::cell::{Cell, RefCell};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const AUTO: u32 = ABS_AUTOHIDE | ABS_ALWAYSONTOP;

struct Falso {
    arquivo: PathBuf,
    barras: RefCell<Vec<Janela>>,
    visivel: Cell<bool>,
    estado: Cell<u32>,
    recusa_esconder: bool,
    /// Pedidos de mostrar e esconder só valem depois de um `esperar`, como no Windows.
    fila: RefCell<Vec<bool>>,
    /// O Explorer volta depois de tantas esperas.
    volta_em: Cell<Option<u32>>,
    feitos: RefCell<Vec<String>>,
}

impl Falso {
    fn novo(nome: &str, estado: u32) -> Falso {
        let pasta = pasta(nome);
        Falso {
            arquivo: pasta.join("Doca").join("barra.json"),
            barras: vec![1, 2].into(),
            visivel: true.into(),
            estado: estado.into(),
            recusa_esconder: false,
            fila: vec![].into(),
            volta_em: None.into(),
            feitos: vec![].into(),
        }
    }
    fn anota(&self, texto: &str) {
        std::fs::create_dir_all(self.arquivo.parent().unwrap()).unwrap();
        std::fs::write(&self.arquivo, texto).unwrap();
    }
    fn assentar(&self) {
        for v in self.fila.borrow_mut().drain(..) {
            self.visivel.set(v);
        }
    }
    fn normal(&self, estado: u32) -> bool {
        self.assentar();
        self.visivel.get() && self.estado.get() == estado && !self.arquivo.exists()
    }
}

impl Sistema for Falso {
    fn barras(&self) -> Vec<Janela> {
        self.barras.borrow().clone()
    }
    fn estado(&self) -> Option<u32> {
        (!self.barras.borrow().is_empty()).then(|| self.estado.get())
    }
    fn definir_estado(&self, estado: u32) {
        self.feitos.borrow_mut().push(format!("estado {estado} anotado={}", self.arquivo.exists()));
        self.estado.set(estado);
    }
    fn mostrar(&self, barra: Janela, sim: bool) -> bool {
        self.feitos.borrow_mut().push(format!("mostrar {barra} {sim} anotado={}", self.arquivo.exists()));
        if !sim && self.recusa_esconder && barra == 2 {
            return false;
        }
        self.fila.borrow_mut().push(sim);
        true
    }
    fn visivel(&self, _: Janela) -> bool {
        self.visivel.get()
    }
    fn esperar(&self) {
        self.assentar();
        if let Some(n) = self.volta_em.get() {
            self.volta_em.set(n.checked_sub(1));
            if n == 0 {
                *self.barras.borrow_mut() = vec![7];
            }
        }
    }
}

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("doca-barra-{}-{nome}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn anota_antes_de_mexer_e_devolve() {
    for original in [0, ABS_ALWAYSONTOP, AUTO] {
        let s = Falso::novo(&format!("ordem{original}"), original);
        esconder_com(&s, &s.arquivo).unwrap();
        let liga = original | ABS_AUTOHIDE;
        assert_eq!(*s.feitos.borrow(), [format!("estado {liga} anotado=true"), "mostrar 1 false anotado=true".into(), "mostrar 2 false anotado=true".into()]);
        assert!(!s.arquivo.with_extension("tmp").exists());
        s.assentar();
        assert!(!s.visivel.get());
        restaurar_com(&s, &s.arquivo).unwrap();
        assert!(s.normal(original));
    }
}

#[test]
fn esconder_de_novo_guarda_o_estado_do_usuario() {
    let s = Falso::novo("dupla", ABS_ALWAYSONTOP);
    esconder_com(&s, &s.arquivo).unwrap();
    // O Explorer reiniciou: barra nova, visível, com o nosso auto-ocultar.
    s.assentar();
    *s.barras.borrow_mut() = vec![9];
    s.visivel.set(true);
    esconder_com(&s, &s.arquivo).unwrap();
    s.assentar();
    assert!(!s.visivel.get());
    assert_eq!(ler(&s.arquivo), Ok(Some(ABS_ALWAYSONTOP)));
    restaurar_com(&s, &s.arquivo).unwrap();
    assert!(s.normal(ABS_ALWAYSONTOP));
}

#[test]
fn restaurar_e_idempotente_e_sem_anotacao_nao_toca_em_nada() {
    let s = Falso::novo("idem", AUTO);
    restaurar_com(&s, &s.arquivo).unwrap();
    assert!(s.feitos.borrow().is_empty());
    esconder_com(&s, &s.arquivo).unwrap();
    restaurar_com(&s, &s.arquivo).unwrap();
    let n = s.feitos.borrow().len();
    restaurar_com(&s, &s.arquivo).unwrap();
    assert_eq!(s.feitos.borrow().len(), n);
}

#[test]
fn esconder_ainda_na_fila_nao_engana_a_conferencia() {
    let s = Falso::novo("fila", ABS_ALWAYSONTOP);
    esconder_com(&s, &s.arquivo).unwrap();
    assert!(s.visivel.get(), "o pedido ainda não foi atendido");
    restaurar_com(&s, &s.arquivo).unwrap();
    assert!(s.normal(ABS_ALWAYSONTOP));
}

#[test]
fn anotacao_corrompida_devolve_o_padrao() {
    for (i, texto) in ["", "{", "[]", r#"{"estado":"x"}"#, r#"{"estado":99}"#, "\0\0\0"].iter().enumerate() {
        let s = Falso::novo(&format!("corrompida{i}"), AUTO);
        s.visivel.set(false);
        s.anota(texto);
        restaurar_com(&s, &s.arquivo).unwrap();
        assert!(s.normal(PADRAO), "{texto:?}");
    }
}

#[test]
fn anotacao_ilegivel_mostra_a_barra_e_fica() {
    let s = Falso::novo("ilegivel", AUTO);
    s.visivel.set(false);
    // Uma pasta no lugar do arquivo: existe e não dá para ler.
    std::fs::create_dir_all(&s.arquivo).unwrap();
    assert!(esconder_com(&s, &s.arquivo).is_err());
    assert!(s.feitos.borrow().is_empty());
    assert!(restaurar_com(&s, &s.arquivo).is_err());
    assert!(s.visivel.get() && pendente_em(&s.arquivo));
}

#[test]
fn sem_explorer_mantem_a_anotacao() {
    let s = Falso::novo("ausente", ABS_ALWAYSONTOP);
    esconder_com(&s, &s.arquivo).unwrap();
    s.assentar();
    s.barras.borrow_mut().clear();
    assert!(restaurar_com(&s, &s.arquivo).is_err());
    assert!(pendente_em(&s.arquivo));
    // Volta no meio da espera.
    s.volta_em.set(Some(3));
    restaurar_com(&s, &s.arquivo).unwrap();
    assert!(s.normal(ABS_ALWAYSONTOP));
    // Ausente ao esconder: não anota nem mexe.
    s.barras.borrow_mut().clear();
    s.feitos.borrow_mut().clear();
    assert!(esconder_com(&s, &s.arquivo).is_err());
    assert!(s.feitos.borrow().is_empty() && !s.arquivo.exists());
}

#[test]
fn falha_ao_anotar_nao_esconde() {
    let s = Falso::novo("semdisco", ABS_ALWAYSONTOP);
    // Um arquivo onde deveria estar a pasta.
    std::fs::write(s.arquivo.parent().unwrap(), "").unwrap();
    assert!(esconder_com(&s, &s.arquivo).is_err());
    assert!(s.feitos.borrow().is_empty() && s.visivel.get());
}

#[test]
fn esconder_pela_metade_desfaz() {
    let s = Falso { recusa_esconder: true, ..Falso::novo("metade", ABS_ALWAYSONTOP) };
    assert!(esconder_com(&s, &s.arquivo).is_err());
    assert!(s.normal(ABS_ALWAYSONTOP));
}

#[test]
fn le_o_estado_de_verdade() {
    let s = Windows;
    println!("barras {:?}, estado {:?}", s.barras(), s.estado());
    if let Some(e) = s.estado() {
        assert!(e <= AUTO);
    }
}

#[test]
fn argumentos_do_guarda() {
    let le = |t: &str| guarda::criacao_nos_argumentos(t.split(' ').map(String::from));
    assert_eq!(le("doca.exe --guarda 12 345"), Some(345));
    assert_eq!(le("doca.exe --guarda 12"), None);
    assert_eq!(le("doca.exe"), None);
}

fn ajudante() -> Child {
    Command::new(std::env::current_exe().unwrap()).args(["--exact", "testes::processo_ajudante", "--ignored"]).stdout(Stdio::null()).spawn().unwrap()
}

#[test]
#[ignore = "só serve de processo para os testes do guarda"]
fn processo_ajudante() {
    std::thread::sleep(Duration::from_secs(20));
}

#[test]
fn guarda_espera_o_processo_morrer_e_insiste() {
    let nota = pasta("guarda").join("barra.json");
    std::fs::write(&nota, "{}").unwrap();
    let mut filho = ajudante();
    let pid = filho.id();
    let criada = guarda::criacao(windows::Win32::Foundation::HANDLE(std::os::windows::io::AsRawHandle::as_raw_handle(&filho)));
    assert!(criada.is_some());
    let n2 = nota.clone();
    let guarda = std::thread::spawn(move || {
        let vezes = Cell::new(0);
        guarda::esperar_e_devolver(pid, criada, || {
            vezes.set(vezes.get() + 1);
            vezes.get() == 2 && std::fs::remove_file(&n2).is_ok()
        });
        vezes.get()
    });
    std::thread::sleep(Duration::from_millis(500));
    assert!(!guarda.is_finished() && nota.exists());
    filho.kill().unwrap();
    filho.wait().unwrap();
    assert_eq!(guarda.join().unwrap(), 2);
    assert!(!nota.exists());
}

#[test]
fn guarda_nao_espera_pid_alheio_nem_inexistente() {
    let mut filho = ajudante();
    let inicio = Instant::now();
    let vezes = Cell::new(0);
    let conta = || {
        vezes.set(vezes.get() + 1);
        true
    };
    // A hora de criação não bate: o pid foi reutilizado.
    guarda::esperar_e_devolver(filho.id(), Some(1), conta);
    // Pids são múltiplos de 4; este não existe.
    guarda::esperar_e_devolver(u32::MAX, Some(1), conta);
    let levou = inicio.elapsed();
    filho.kill().unwrap();
    filho.wait().unwrap();
    assert_eq!(vezes.get(), 2);
    assert!(levou < Duration::from_secs(5));
}
