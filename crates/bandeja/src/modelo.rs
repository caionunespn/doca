//! O pedido de Shell_NotifyIcon como chega pelo fio e a lista de ícones que ele monta. Sem chamadas ao Windows.
//! A forma dos dados foi conferida com o ManagedShell (Apache-2.0, github.com/cairoshell/ManagedShell).
use doca_tipos::{Botao, IconeBandeja, Imagem, Janela};
use std::sync::Arc;
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NIS_HIDDEN, NOTIFY_ICON_DATA_FLAGS, NOTIFY_ICON_MESSAGE,
};
use windows::Win32::UI::WindowsAndMessaging::{WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP};

/// Volume, rede e energia do próprio Windows, que a dock já mostra: 7820ae73, 74 e 75-23e3-4229-82c1-e41cb67d5b9c.
const DO_SISTEMA: [u128; 3] = [0x7820ae73_23e3_4229_82c1_e41cb67d5b9c, 0x7820ae74_23e3_4229_82c1_e41cb67d5b9c, 0x7820ae75_23e3_4229_82c1_e41cb67d5b9c];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chave {
    Guid(u128),
    Janela(Janela, u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pedido {
    pub acao: NOTIFY_ICON_MESSAGE,
    pub chave: Chave,
    pub janela: Janela,
    uid: u32,
    /// `None` em cada campo que o pedido não manda mudar.
    retorno: Option<u32>,
    /// Identificador do ícone; 0 tira o que havia.
    pub hicon: Option<isize>,
    dica: Option<String>,
    /// Estado e máscara.
    estado: Option<(u32, u32)>,
    versao: Option<u32>,
}

/// Os identificadores vêm em 32 bits e valem nos 64 com o sinal estendido.
fn identificador(v: u32) -> isize {
    v as i32 as isize
}

/// Lê assinatura, ação e NOTIFYICONDATA de 32 bits. `None` se faltar o começo obrigatório; campos que
/// não couberam no tamanho recebido ou no declarado contam como não enviados.
pub fn decodificar(dados: &[u8]) -> Option<Pedido> {
    let acao = NOTIFY_ICON_MESSAGE(numero(dados, 4)?);
    let nid = dados.get(8..)?;
    let declarado = numero(nid, 0)? as usize;
    let nid = &nid[..nid.len().min(declarado)];
    let (janela, uid, marcas) = (identificador(numero(nid, 4)?), numero(nid, 8)?, NOTIFY_ICON_DATA_FLAGS(numero(nid, 12)?));
    let tem = |m: NOTIFY_ICON_DATA_FLAGS| marcas.0 & m.0 != 0;
    let retorno = numero(nid, 16)?;
    let hicon = identificador(numero(nid, 20)?);
    let guid = if tem(NIF_GUID) { guid(nid.get(936..952)?) } else { 0 };
    Some(Pedido {
        acao,
        chave: if guid != 0 { Chave::Guid(guid) } else { Chave::Janela(janela, uid) },
        janela,
        uid,
        retorno: tem(NIF_MESSAGE).then_some(retorno),
        hicon: tem(NIF_ICON).then_some(hicon),
        dica: tem(NIF_TIP).then(|| texto(&nid[24..nid.len().min(280)])),
        estado: if tem(NIF_STATE) { numero(nid, 280).zip(numero(nid, 284)) } else { None },
        versao: numero(nid, 800),
    })
}

fn numero(d: &[u8], em: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(em..em + 4)?.try_into().ok()?))
}

fn guid(d: &[u8]) -> u128 {
    let mut b = [0u8; 16];
    b.copy_from_slice(d);
    b[..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    u128::from_be_bytes(b)
}

fn texto(d: &[u8]) -> String {
    let u: Vec<u16> = d.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes([p[0], p[1]])).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&u)
}

struct Item {
    chave: Chave,
    janela: Janela,
    uid: u32,
    retorno: u32,
    versao: u32,
    estado: u32,
    dica: String,
    icone: Option<Arc<Imagem>>,
}

#[derive(Default)]
pub struct Modelo(Vec<Item>);

impl Modelo {
    /// `imagem` é a cópia de `p.hicon`; `aceito`, a resposta do Explorer.
    pub fn aplicar(&mut self, p: Pedido, imagem: Option<Arc<Imagem>>, aceito: bool, viva: impl Fn(Janela) -> bool) {
        let achado = self.0.iter().position(|i| i.chave == p.chave);
        if p.acao == NIM_DELETE {
            if let Some(i) = achado {
                self.0.remove(i);
            }
            return;
        }
        if p.acao == NIM_SETVERSION {
            if let (Some(i), Some(v @ 0..=4)) = (achado, p.versao) {
                self.0[i].versao = v;
            }
            return;
        }
        // Um NIM_MODIFY aceito de ícone que não conhecemos é de quem já estava lá e não ouviu o TaskbarCreated.
        let novo = p.acao == NIM_ADD || (p.acao == NIM_MODIFY && aceito && p.retorno.is_some() && p.hicon.is_some());
        if p.acao != NIM_ADD && p.acao != NIM_MODIFY {
            return;
        }
        let i = match achado {
            Some(i) => i,
            None if novo && viva(p.janela) => {
                self.0.push(Item { chave: p.chave, janela: p.janela, uid: p.uid, retorno: 0, versao: 0, estado: 0, dica: String::new(), icone: None });
                self.0.len() - 1
            }
            None => return,
        };
        let item = &mut self.0[i];
        if p.acao == NIM_ADD {
            // O Explorer recusa o que já existe; só vale se for do mesmo dono, ou se o antigo morreu.
            if !aceito && item.janela != p.janela && viva(item.janela) {
                return;
            }
            item.janela = p.janela;
            item.uid = p.uid;
            // Aceito, ele começa do zero. Recusado, o Explorer guarda a versão de antes de nós, e a única pista é este campo.
            if aceito {
                (item.versao, item.estado) = (0, 0);
            } else if let Some(v @ 1..=4) = p.versao {
                item.versao = v;
            }
        }
        if let Some(r) = p.retorno {
            item.retorno = r;
        }
        if p.hicon.is_some() {
            item.icone = imagem;
        }
        if let Some(d) = p.dica {
            item.dica = d;
        }
        if let Some((estado, mascara)) = p.estado {
            item.estado = item.estado & !mascara | estado & mascara;
        }
    }

    pub fn tirar_mortos(&mut self, viva: impl Fn(Janela) -> bool) -> bool {
        let antes = self.0.len();
        self.0.retain(|i| viva(i.janela));
        self.0.len() != antes
    }

    pub fn lista(&self) -> Vec<IconeBandeja> {
        self.0
            .iter()
            .filter(|i| i.estado & NIS_HIDDEN.0 == 0 && !matches!(i.chave, Chave::Guid(g) if DO_SISTEMA.contains(&g)))
            .map(|i| IconeBandeja { id: nome(i.chave), dica: i.dica.clone(), icone: i.icone.clone() })
            .collect()
    }

    /// A janela e as mensagens (código, wParam, lParam) de um clique, na ordem em que o Explorer as manda.
    /// O segundo clique de um duplo não repete o primeiro, que já foi como `Esquerdo`.
    pub fn clique(&self, id: &str, b: Botao, x: i32, y: i32) -> Option<(Janela, Vec<(u32, usize, isize)>)> {
        let i = self.0.iter().find(|i| nome(i.chave) == id).filter(|i| i.retorno != 0)?;
        let (aperta, solta, escolhe) = match b {
            Botao::Esquerdo => (WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT),
            Botao::Duplo => (WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT),
            Botao::Direito => (WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU),
        };
        let par = |baixo: u32, alto: u32| (baixo & 0xffff) | (alto << 16);
        let eventos = [aperta, solta, escolhe].into_iter().take(if i.versao >= 3 { 3 } else { 2 });
        let mensagens = eventos.map(|e| if i.versao >= 4 { (i.retorno, par(x as u32, y as u32) as usize, par(e, i.uid) as i32 as isize) } else { (i.retorno, i.uid as usize, e as isize) });
        Some((i.janela, mensagens.collect()))
    }
}

fn nome(c: Chave) -> String {
    match c {
        Chave::Guid(g) => format!("{g:032x}"),
        Chave::Janela(j, uid) => format!("{j:x}:{uid}"),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn fio(acao: NOTIFY_ICON_MESSAGE, marcas: u32, uid: u32) -> Vec<u8> {
        let mut d = vec![0u8; 8 + 956];
        let mut por = |em: usize, v: u32| d[em..em + 4].copy_from_slice(&v.to_le_bytes());
        por(0, 0x34753423);
        por(4, acao.0);
        por(8, 956);
        por(12, 0x10);
        por(16, uid);
        por(20, marcas);
        por(24, 0x8001);
        por(28, 0xffff_fff0);
        for (i, c) in "Olá".encode_utf16().enumerate() {
            d[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        d
    }
    fn por(mut d: Vec<u8>, em: usize, v: u32) -> Vec<u8> {
        d[8 + em..12 + em].copy_from_slice(&v.to_le_bytes());
        d
    }
    fn imagem(v: u8) -> Option<Arc<Imagem>> {
        Some(Arc::new(Imagem { largura: 1, altura: 1, bgra: vec![v; 4] }))
    }
    const TUDO: u32 = 1 | 2 | 4;

    #[test]
    fn le_o_fio() {
        let p = decodificar(&fio(NIM_ADD, TUDO, 7)).unwrap();
        assert_eq!((p.acao, p.chave, p.retorno, p.hicon, p.dica.as_deref()), (NIM_ADD, Chave::Janela(0x10, 7), Some(0x8001), Some(-16), Some("Olá")));
        assert_eq!(p.estado, None);
        let mut g = fio(NIM_ADD, NIF_GUID.0, 7);
        g[8 + 936..8 + 952].copy_from_slice(&[0x73, 0xae, 0x20, 0x78, 0xe3, 0x23, 0x29, 0x42, 0x82, 0xc1, 0xe4, 0x1c, 0xb6, 0x7d, 0x5b, 0x9c]);
        assert_eq!(decodificar(&g).unwrap().chave, Chave::Guid(DO_SISTEMA[0]));
    }

    #[test]
    fn fio_curto_ou_malformado() {
        // Nenhum tamanho recebido ou declarado pode derrubar a leitura.
        let inteiro = fio(NIM_ADD, u32::MAX, 7);
        for n in 0..=inteiro.len() {
            let r = decodificar(&inteiro[..n]);
            assert!(n >= 8 + 952 || r.is_none(), "sem o GUID prometido, {n}");
            _ = decodificar(&por(inteiro.clone(), 0, n as u32));
        }
        let sem_guid = fio(NIM_ADD, TUDO | NIF_STATE.0, 7);
        for n in 0..=sem_guid.len() {
            assert_eq!(decodificar(&sem_guid[..n]).is_some(), n >= 8 + 24, "{n}");
        }
        assert!(decodificar(&por(sem_guid.clone(), 0, u32::MAX)).is_some());
        // A estrutura mais antiga: dica de 64 letras e nada depois.
        let p = decodificar(&por(sem_guid, 0, 152)).unwrap();
        assert_eq!((p.dica.as_deref(), p.estado, p.versao), (Some("Olá"), None, None));
        // Dica sem o zero no fim.
        let mut cheia = fio(NIM_ADD, TUDO, 7);
        cheia[32..].fill(b'a');
        assert_eq!(decodificar(&cheia).unwrap().dica.unwrap().chars().count(), 128);
    }

    #[test]
    fn adiciona_muda_e_tira() {
        let mut m = Modelo::default();
        let mut faz = |d: Vec<u8>, img, aceito| {
            m.aplicar(decodificar(&d).unwrap(), img, aceito, |_| true);
            m.lista()
        };
        assert!(faz(fio(NIM_MODIFY, 4, 1), None, true).is_empty(), "mudança incompleta de desconhecido");
        assert!(faz(fio(NIM_MODIFY, TUDO, 1), imagem(1), false).is_empty(), "mudança recusada");
        assert_eq!(faz(fio(NIM_MODIFY, TUDO, 1), imagem(1), true).len(), 1, "já estava no Explorer");
        assert_eq!(faz(fio(NIM_ADD, TUDO, 1), imagem(1), false).len(), 1, "registrou de novo");
        assert_eq!(faz(fio(NIM_ADD, TUDO, 2), imagem(2), true).len(), 2);
        let l = faz(fio(NIM_MODIFY, 2, 2), imagem(3), true);
        assert_eq!((l[1].icone.clone(), l[1].dica.as_str()), (imagem(3), "Olá"), "só o ícone mudou");
        let esconde = por(por(fio(NIM_MODIFY, 8, 2), 280, 1), 284, 1);
        assert_eq!(faz(esconde, None, true).len(), 1);
        assert_eq!(faz(por(fio(NIM_MODIFY, 8, 2), 284, 1), None, true).len(), 2, "voltou");
        assert_eq!(faz(fio(NIM_DELETE, 0, 1), None, true).len(), 1);
        assert!(!m.tirar_mortos(|_| true));
        assert!(m.tirar_mortos(|_| false) && m.lista().is_empty());
    }

    #[test]
    fn esconde_os_do_sistema() {
        let mut m = Modelo::default();
        let mut p = decodificar(&fio(NIM_ADD, TUDO, 1)).unwrap();
        p.chave = Chave::Guid(DO_SISTEMA[2]);
        m.aplicar(p, None, true, |_| true);
        assert!(m.lista().is_empty());
    }

    #[test]
    fn clique_conforme_a_versao() {
        let mut m = Modelo::default();
        m.aplicar(decodificar(&fio(NIM_ADD, TUDO, 5)).unwrap(), None, true, |_| true);
        let versao = |m: &mut Modelo, v| m.aplicar(decodificar(&por(fio(NIM_SETVERSION, 0, 5), 800, v)).unwrap(), None, true, |_| true);
        assert_eq!(m.clique("10:5", Botao::Esquerdo, 1, 2).unwrap(), (0x10, vec![(0x8001, 5, 0x201), (0x8001, 5, 0x202)]));
        versao(&mut m, 3);
        assert_eq!(m.clique("10:5", Botao::Direito, 1, 2).unwrap().1[2], (0x8001, 5, 0x7b));
        versao(&mut m, 4);
        assert_eq!(m.clique("10:5", Botao::Direito, -1, 2).unwrap().1[2], (0x8001, 0x2ffff, 0x5007b));
        assert_eq!(m.clique("10:5", Botao::Duplo, 1, 2).unwrap().1[0], (0x8001, 0x20001, 0x50203));
        versao(&mut m, 9);
        assert_eq!(m.clique("10:5", Botao::Esquerdo, 1, 2).unwrap().1.len(), 3, "versão inválida é ignorada");
        assert!(m.clique("outro", Botao::Esquerdo, 1, 2).is_none());
    }
}
