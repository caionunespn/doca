//! O estado da Lixeira, o desenho dela e o esvaziar.
use crate::desinstalar::ler;
use crate::{pixels, sem_cancelar, Com};
use doca_tipos::{Imagem, LIXEIRA};
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
use windows::Win32::UI::Shell::{SHDefExtractIconW, SHEmptyRecycleBinW, SHQueryRecycleBinW, SHQUERYRBINFO};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, DestroyIcon, GetIconInfo, ASFW_ANY, HICON, ICONINFO};
use windows_core::{HSTRING, PCWSTR};

/// Soma as lixeiras de todos os discos. Sem conseguir perguntar, `false`: o esvaziar continua à mão.
pub fn lixeira_vazia() -> bool {
    let _com = Com::novo();
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_ok() && info.i64NumItems == 0
}

/// Apaga de vez o que está na Lixeira, depois que o Windows confirma com a pessoa.
pub fn esvaziar_lixeira() -> Result<(), String> {
    // Vazia, o Windows responde com um erro.
    if lixeira_vazia() {
        return Ok(());
    }
    let _com = Com::novo();
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        // Sem nenhuma opção: com a confirmação e o andamento do Windows.
        SHEmptyRecycleBinW(None, PCWSTR::null(), 0).or_else(sem_cancelar).map_err(|e| doca_idioma::tf("não esvaziou a Lixeira: {}", &[&e.message()]))
    }
}

/// O desenho de cada estado vem do registro, onde o tema da pessoa o põe. O item da Lixeira no shell
/// só muda depois que o Explorador percebe a troca.
pub(crate) fn desenho(vazia: bool, lado: u32) -> Option<Imagem> {
    let valor = HSTRING::from(if vazia { "empty" } else { "full" });
    let lugares = [(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\CLSID"), (HKEY_CLASSES_ROOT, "CLSID")];
    lugares.iter().find_map(|(raiz, chave)| {
        let local = unsafe { ler(*raiz, PCWSTR(HSTRING::from(format!(r"{chave}\{}\DefaultIcon", &LIXEIRA[2..])).as_ptr()), PCWSTR(valor.as_ptr())) };
        let (arquivo, indice) = local.rsplit_once(',')?;
        extrair(arquivo.trim().trim_matches('"'), indice.trim().parse().ok()?, lado)
    })
}

fn extrair(arquivo: &str, indice: i32, lado: u32) -> Option<Imagem> {
    unsafe {
        let mut icone = HICON::default();
        // Um ícone que não existe é sucesso, com nada dentro.
        if SHDefExtractIconW(&HSTRING::from(arquivo), indice, 0, Some(&mut icone), None, lado & 0xffff).is_err() || icone.is_invalid() {
            return None;
        }
        let mut info = ICONINFO::default();
        let lido = GetIconInfo(icone, &mut info);
        let _ = DestroyIcon(icone);
        lido.ok()?;
        let imagem = pixels(info.hbmColor);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        imagem
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cheia_e_vazia_tem_desenhos_diferentes() {
        let [cheia, vazia] = [false, true].map(|v| desenho(v, 96).unwrap());
        assert_eq!((cheia.largura, cheia.altura), (96, 96));
        assert!(cheia != vazia);
        assert!(extrair(r"C:\nao\existe.dll", -1, 96).is_none());
    }
}
