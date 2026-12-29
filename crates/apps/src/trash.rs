//! O estado da Lixeira, o desenho dela e o esvaziar.
use crate::uninstall::read;
use crate::{ignore_cancel, pixels, Com};
use doca_types::{Image, TRASH};
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
use windows::Win32::UI::Shell::{SHDefExtractIconW, SHEmptyRecycleBinW, SHQueryRecycleBinW, SHQUERYRBINFO};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, DestroyIcon, GetIconInfo, ASFW_ANY, HICON, ICONINFO};
use windows_core::{HSTRING, PCWSTR};

/// Soma as lixeiras de todos os discos. Sem conseguir perguntar, `false`: o esvaziar continua à mão.
pub fn trash_is_empty() -> bool {
    let _com = Com::fresh();
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_ok() && info.i64NumItems == 0
}

/// Apaga de vez o que está na Lixeira, depois que o Windows confirma com a pessoa.
pub fn empty_trash() -> Result<(), String> {
    // Vazia, o Windows responde com um erro.
    if trash_is_empty() {
        return Ok(());
    }
    let _com = Com::fresh();
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        // Sem nenhuma opção: com a confirmação e o andamento do Windows.
        SHEmptyRecycleBinW(None, PCWSTR::null(), 0).or_else(ignore_cancel).map_err(|e| doca_i18n::tf("não esvaziou a Lixeira: {}", &[&e.message()]))
    }
}

/// O desenho de cada estado vem do registro, onde o tema da pessoa o põe. O item da Lixeira no shell
/// só muda depois que o Explorador percebe a troca.
pub(crate) fn drawing(is_blank: bool, side: u32) -> Option<Image> {
    let value = HSTRING::from(if is_blank { "empty" } else { "full" });
    let placements = [(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\CLSID"), (HKEY_CLASSES_ROOT, "CLSID")];
    placements.iter().find_map(|(root, key_id)| {
        let local = unsafe { read(*root, PCWSTR(HSTRING::from(format!(r"{key_id}\{}\DefaultIcon", &TRASH[2..])).as_ptr()), PCWSTR(value.as_ptr())) };
        let (file, index) = local.rsplit_once(',')?;
        extract(file.trim().trim_matches('"'), index.trim().parse().ok()?, side)
    })
}

fn extract(file: &str, index: i32, side: u32) -> Option<Image> {
    unsafe {
        let mut icon = HICON::default();
        // Um ícone que não existe é sucesso, com nada dentro.
        if SHDefExtractIconW(&HSTRING::from(file), index, 0, Some(&mut icon), None, side & 0xffff).is_err() || icon.is_invalid() {
            return None;
        }
        let mut info = ICONINFO::default();
        let read_result = GetIconInfo(icon, &mut info);
        let _ = DestroyIcon(icon);
        read_result.ok()?;
        let image = pixels(info.hbmColor);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_and_empty_have_different_drawings() {
        let [fullscreen, is_blank] = [false, true].map(|v| drawing(v, 96).unwrap());
        assert_eq!((fullscreen.width, fullscreen.height), (96, 96));
        assert!(fullscreen != is_blank);
        assert!(extract(r"C:\nao\existe.dll", -1, 96).is_none());
    }
}
