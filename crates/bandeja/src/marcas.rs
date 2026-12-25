//! O que os programas mandam por ITaskbarList3, guardado por janela. Sem chamadas ao Windows.
//! Os números das mensagens são os do ManagedShell (Apache-2.0, github.com/cairoshell/ManagedShell),
//! conferidos no explorerframe.dll do Windows 11 26300 e com `examples/progresso.rs`.
use doca_tipos::{Imagem, Janela, Marca, Progresso};
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::UI::Shell::{TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NORMAL, TBPF_PAUSED};
use windows::Win32::UI::WindowsAndMessaging::WM_USER;

/// wParam é a janela; lParam, a fração.
pub const PROGRESSO: u32 = WM_USER + 64;
/// lParam são os TBPF_*.
pub const ESTADO: u32 = WM_USER + 65;
/// lParam é um HICON que só vale enquanto quem mandou espera.
pub const SELO: u32 = WM_USER + 79;
/// As que levam memória dividida em lParam: botões da miniatura (pôr, mudar, imagens), dica, recorte e
/// descrição do selo.
pub const COM_MEMORIA: [u32; 6] = [WM_USER + 76, WM_USER + 77, WM_USER + 78, WM_USER + 80, WM_USER + 81, WM_USER + 85];
/// O que o explorerframe manda quando terminou.
const CHEIO: f32 = 0xfffe as f32;

#[derive(Default)]
pub struct Marcas(HashMap<Janela, Estado>);

#[derive(Default)]
struct Estado {
    /// TBPF_*; 0 é sem progresso.
    tipo: i32,
    valor: f32,
    selo: Option<Arc<Imagem>>,
}

impl Marcas {
    fn mudar(&mut self, janela: Janela, f: impl FnOnce(&mut Estado)) {
        let e = self.0.entry(janela).or_default();
        f(e);
        if e.tipo == 0 && e.selo.is_none() {
            self.0.remove(&janela);
        }
    }

    pub fn progresso(&mut self, janela: Janela, valor: isize) {
        self.mudar(janela, |e| {
            e.valor = (valor as f32 / CHEIO).clamp(0.0, 1.0);
            // Dar um valor mostra o progresso normal, menos se estiver parado ou com erro.
            if e.tipo & (TBPF_ERROR.0 | TBPF_PAUSED.0) == 0 {
                e.tipo = TBPF_NORMAL.0;
            }
        });
    }

    pub fn estado(&mut self, janela: Janela, tipo: isize) {
        self.mudar(janela, |e| {
            e.tipo = tipo as i32 & (TBPF_INDETERMINATE.0 | TBPF_NORMAL.0 | TBPF_ERROR.0 | TBPF_PAUSED.0);
            if e.tipo == 0 {
                e.valor = 0.0;
            }
        });
    }

    pub fn selo(&mut self, janela: Janela, selo: Option<Arc<Imagem>>) {
        self.mudar(janela, |e| e.selo = selo);
    }

    pub fn tirar_mortas(&mut self, viva: impl Fn(Janela) -> bool) -> bool {
        let antes = self.0.len();
        self.0.retain(|j, _| viva(*j));
        self.0.len() != antes
    }

    pub fn mapa(&self) -> HashMap<Janela, Marca> {
        self.0
            .iter()
            .map(|(j, e)| {
                let progresso = match e.tipo {
                    0 => None,
                    t if t & TBPF_ERROR.0 != 0 => Some(Progresso::Erro(e.valor)),
                    t if t & TBPF_PAUSED.0 != 0 => Some(Progresso::Pausado(e.valor)),
                    t if t & TBPF_NORMAL.0 != 0 => Some(Progresso::Normal(e.valor)),
                    _ => Some(Progresso::Sem),
                };
                (*j, Marca { contagem: None, selo: e.selo.clone(), progresso })
            })
            .collect()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn progresso_estado_e_selo() {
        let mut m = Marcas::default();
        let p = |m: &Marcas| m.mapa().get(&1).and_then(|m| m.progresso);
        m.progresso(1, 0x7fff);
        assert_eq!(p(&m), Some(Progresso::Normal(0.5)), "sem estado, vira normal");
        m.estado(1, 8);
        assert_eq!(p(&m), Some(Progresso::Pausado(0.5)), "guarda o valor");
        m.progresso(1, 0xfffe);
        assert_eq!(p(&m), Some(Progresso::Pausado(1.0)), "o valor não tira a pausa");
        m.estado(1, 4);
        assert_eq!(p(&m), Some(Progresso::Erro(1.0)));
        m.estado(1, 1);
        assert_eq!(p(&m), Some(Progresso::Sem));
        m.progresso(1, -5);
        assert_eq!(p(&m), Some(Progresso::Normal(0.0)), "número estranho não passa da faixa");
        let selo = Some(Arc::new(Imagem { largura: 1, altura: 1, bgra: vec![1, 2, 3, 255] }));
        m.selo(1, selo.clone());
        m.estado(1, 0);
        assert_eq!(m.mapa(), HashMap::from([(1, Marca { contagem: None, selo, progresso: None })]));
        m.selo(1, None);
        assert!(m.0.is_empty(), "marca vazia sai");
        m.estado(2, 2);
        assert!(!m.tirar_mortas(|_| true) && m.tirar_mortas(|_| false) && m.mapa().is_empty());
    }
}
