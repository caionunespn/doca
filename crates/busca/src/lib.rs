//! O que a busca acha além dos aplicativos: contas, Configurações e arquivos. Nada de internet.
mod arquivos;
mod configuracoes;
mod conta;
mod conversao;
mod datas;

use doca_idioma::t;
use doca_tipos::{Achado, App, TipoAchado};
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::Globalization::{NormalizationD, NormalizeString};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;

/// Pode demorar: chamar fora da thread da interface. `ainda` diz se o texto continua valendo.
pub fn buscar(texto: &str, ainda: &dyn Fn() -> bool) -> Vec<Achado> {
    let texto = texto.trim();
    let timer = timer(texto);
    let conta = datas::calcular(texto).or_else(|| conversao::converter(texto)).or_else(|| conta::calcular(texto)).map(|r| Achado {
        id: "conta".into(),
        titulo: r,
        detalhe: texto.into(),
        tipo: TipoAchado::Conta,
        icone: None,
    });
    let mut v: Vec<Achado> = timer.into_iter().chain(conta).chain(configuracoes::procurar(texto)).collect();
    v.extend(arquivos::procurar(texto, ainda));
    if ainda() {
        v
    } else {
        vec![]
    }
}

fn timer(texto: &str) -> Option<Achado> {
    let limpa = texto.trim().to_lowercase();
    if limpa == "pomodoro" {
        return Some(Achado { id: "timer:pomodoro".into(), titulo: "25:00 · 5:00".into(), detalhe: t("Pomodoro").into(), tipo: TipoAchado::Timer, icone: None });
    }
    // As línguas sem espaços escrevem o número grudado na palavra.
    let resto =
        std::iter::once("timer").chain(t("temporizador cronometro cronômetro").split(' ')).find_map(|p| limpa.strip_prefix(p).filter(|r| r.starts_with(char::is_whitespace) || !p.is_ascii()))?;
    let seg = doca_tipos::ler_tempo(resto)?;
    Some(Achado { id: format!("timer:{seg}"), titulo: doca_tipos::formatar_tempo(seg), detalhe: t("Timer").into(), tipo: TipoAchado::Timer, icone: None })
}

/// Abre o arquivo ou a configuração; numa conta, copia o resultado.
pub fn abrir(a: &Achado) -> Result<(), String> {
    match a.tipo {
        TipoAchado::Conta => copiar(&a.titulo),
        TipoAchado::Timer => Ok(()),
        TipoAchado::Configuracao if configuracoes::existe(&a.id) => doca_apps::abrir_endereco(&a.id),
        TipoAchado::Configuracao => Err(format!("configuração desconhecida: {}", a.id)),
        // Sem isto, um id qualquer abriria um programa do menu Iniciar.
        TipoAchado::Arquivo if !Path::new(&a.id).is_absolute() => Err(format!("não é um arquivo: {}", a.titulo)),
        TipoAchado::Arquivo => doca_apps::abrir(&App { id: a.id.clone(), nome: a.titulo.clone(), exe: None }),
    }
}

/// Outro programa pode estar com ela aberta por um instante. Quem abre fecha.
unsafe fn abrir_area() -> windows_core::Result<()> {
    let mut aberta = OpenClipboard(None);
    for _ in 0..10 {
        if aberta.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
        aberta = OpenClipboard(None);
    }
    aberta
}

/// O começo do texto que está na área de transferência.
pub fn copiado() -> Option<String> {
    const MAXIMO: usize = 4096;
    unsafe {
        abrir_area().ok()?;
        let texto = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|h| {
            let m = HGLOBAL(h.0);
            let p = GlobalLock(m) as *const u16;
            if p.is_null() {
                return None;
            }
            // O tamanho é o do bloco: quem copiou pode não ter posto o zero do fim.
            let v = std::slice::from_raw_parts(p, (GlobalSize(m) / 2).min(MAXIMO));
            let s = String::from_utf16_lossy(v.split(|&u| u == 0).next().unwrap_or_default());
            let _ = GlobalUnlock(m);
            Some(s)
        });
        let _ = CloseClipboard();
        texto
    }
}

pub fn copiar(texto: &str) -> Result<(), String> {
    let falha = |e: windows_core::Error| doca_idioma::tf("não copiou: {}", &[&e.message()]);
    let utf: Vec<u16> = texto.encode_utf16().chain([0]).collect();
    unsafe {
        abrir_area().map_err(falha)?;
        let r = (|| {
            let m = GlobalAlloc(GMEM_MOVEABLE, utf.len() * 2)?;
            let p = GlobalLock(m) as *mut u16;
            if p.is_null() {
                let e = windows_core::Error::from_thread();
                let _ = GlobalFree(Some(m));
                return Err(e);
            }
            p.copy_from_nonoverlapping(utf.as_ptr(), utf.len());
            let _ = GlobalUnlock(m);
            // Se der certo, a memória passa a ser do Windows.
            EmptyClipboard().and_then(|_| SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(m.0)))).inspect_err(|_| {
                let _ = GlobalFree(Some(m));
            })
        })();
        let _ = CloseClipboard();
        r.map(|_| ()).map_err(falha)
    }
}

/// Em minúsculas, sem acentos, com um espaço no lugar de cada pontuação.
fn simples(s: &str) -> String {
    let de: Vec<u16> = s.encode_utf16().collect();
    let mut para = vec![0u16; de.len() * 4 + 8];
    let n = unsafe { NormalizeString(NormalizationD, &de, Some(&mut para)) };
    let aberto = if n > 0 { String::from_utf16_lossy(&para[..n as usize]) } else { s.to_string() };
    let limpo: String =
        aberto.chars().filter(|c| !matches!(c, '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}')).flat_map(char::to_lowercase).map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    limpo.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn conta_primeiro_e_nada_se_o_texto_mudou() {
        let v = buscar("15% de 300", &|| true);
        assert_eq!((v[0].titulo.as_str(), v[0].detalhe.as_str(), v[0].tipo), ("45", "15% de 300", TipoAchado::Conta));
        let t = buscar("timer 1h30", &|| true);
        assert_eq!((t[0].id.as_str(), t[0].titulo.as_str(), t[0].tipo), ("timer:5400", "1:30:00", TipoAchado::Timer));
        assert_eq!(buscar("pomodoro", &|| true)[0].id, "timer:pomodoro");
        assert!(buscar("timer", &|| true).iter().all(|a| a.tipo != TipoAchado::Timer));
        let ordem = |t| [TipoAchado::Timer, TipoAchado::Conta, TipoAchado::Configuracao, TipoAchado::Arquivo].iter().position(|x| *x == t).unwrap();
        for texto in ["15% de 300", "som", "rede"] {
            let v = buscar(texto, &|| true);
            assert!(v.is_sorted_by_key(|a| ordem(a.tipo)));
            for (t, n) in [(TipoAchado::Conta, 1), (TipoAchado::Configuracao, 4), (TipoAchado::Arquivo, 6)] {
                assert!(v.iter().filter(|a| a.tipo == t).count() <= n);
            }
        }
        assert!(buscar("som", &|| false).is_empty());
        assert!(buscar("", &|| true).is_empty());
    }

    #[test]
    fn abrir_recusa_o_que_nao_veio_daqui() {
        let a = |id: &str, tipo| Achado { id: id.into(), titulo: String::new(), detalhe: String::new(), tipo, icone: None };
        assert!(abrir(&a("ms-settings:inventada", TipoAchado::Configuracao)).is_err());
        assert!(abrir(&a(r"C:\Windows\System32\calc.exe", TipoAchado::Configuracao)).is_err());
        for id in ["Chrome", "https://a.b", "calc.exe", r"C:\nao\existe\nunca.txt"] {
            assert!(abrir(&a(id, TipoAchado::Arquivo)).is_err(), "{id}");
        }
    }
}
