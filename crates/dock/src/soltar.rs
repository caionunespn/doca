//! Arquivos arrastados de outro programa para a dock.
use crate::Interno;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use windows::core::*;
use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

#[implement(IDropTarget)]
pub struct Recebe {
    d: Weak<Interno>,
}

impl Recebe {
    pub(crate) fn novo(d: &Rc<Interno>) -> IDropTarget {
        Recebe { d: Rc::downgrade(d) }.into()
    }
    fn passa(&self, p: &POINTL, efeito: *mut DROPEFFECT) {
        let quer = self.d.upgrade().is_some_and(|d| d.sobrevoa(p.x, p.y));
        // SAFETY: o OLE passa um número dele, válido durante a chamada.
        if let Some(e) = unsafe { efeito.as_mut() } {
            let pode = [DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE].into_iter().find(|x| e.0 & x.0 != 0);
            *e = pode.filter(|_| quer).unwrap_or(DROPEFFECT_NONE);
        }
    }
}

impl IDropTarget_Impl for Recebe_Impl {
    fn DragEnter(&self, dados: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, efeito: *mut DROPEFFECT) -> Result<()> {
        if let Some(d) = self.d.upgrade() {
            d.chegam(dados.as_ref().map(arquivos).unwrap_or_default());
        }
        self.passa(p, efeito);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, p: &POINTL, efeito: *mut DROPEFFECT) -> Result<()> {
        self.passa(p, efeito);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(d) = self.d.upgrade() {
            d.vao_embora();
        }
        Ok(())
    }
    fn Drop(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, efeito: *mut DROPEFFECT) -> Result<()> {
        self.passa(p, efeito);
        // Quem move os arquivos somos nós: respondendo "movido", o programa de origem apagaria os dele.
        // SAFETY: como em `passa`.
        if let Some(e) = unsafe { efeito.as_mut() } {
            *e = DROPEFFECT_NONE;
        }
        if let Some(d) = self.d.upgrade() {
            d.recebe_arquivos();
        }
        Ok(())
    }
}

fn arquivos(dados: &IDataObject) -> Vec<PathBuf> {
    let formato = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    // SAFETY: a lista é lida antes de o meio ser solto, com buffers do tamanho que o Windows pediu.
    unsafe {
        let Ok(mut meio) = dados.GetData(&formato) else { return vec![] };
        let h = HDROP(meio.u.hGlobal.0);
        let v = (0..DragQueryFileW(h, u32::MAX, None))
            .map(|i| {
                let mut nome = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
                let n = DragQueryFileW(h, i, Some(&mut nome)) as usize;
                PathBuf::from(String::from_utf16_lossy(&nome[..n]))
            })
            .collect();
        ReleaseStgMedium(&mut meio);
        v
    }
}
