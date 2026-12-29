//! Arquivos arrastados de outro programa para a dock.
use crate::Internal;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use windows::core::*;
use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

#[implement(IDropTarget)]
pub struct Receives {
    d: Weak<Internal>,
}

impl Receives {
    pub(crate) fn fresh(d: &Rc<Internal>) -> IDropTarget {
        Receives { d: Rc::downgrade(d) }.into()
    }
    fn passes(&self, p: &POINTL, effect_fn: *mut DROPEFFECT) {
        let wants = self.d.upgrade().is_some_and(|d| d.hovers(p.x, p.y));
        // SAFETY: o OLE passa um número dele, válido durante a chamada.
        if let Some(e) = unsafe { effect_fn.as_mut() } {
            let can = [DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE].into_iter().find(|x| e.0 & x.0 != 0);
            *e = can.filter(|_| wants).unwrap_or(DROPEFFECT_NONE);
        }
    }
}

impl IDropTarget_Impl for Receives_Impl {
    fn DragEnter(&self, info_data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, effect_fn: *mut DROPEFFECT) -> Result<()> {
        if let Some(d) = self.d.upgrade() {
            d.arrive(info_data.as_ref().map(files).unwrap_or_default());
        }
        self.passes(p, effect_fn);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, p: &POINTL, effect_fn: *mut DROPEFFECT) -> Result<()> {
        self.passes(p, effect_fn);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(d) = self.d.upgrade() {
            d.go_away();
        }
        Ok(())
    }
    fn Drop(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, effect_fn: *mut DROPEFFECT) -> Result<()> {
        self.passes(p, effect_fn);
        // Quem move os arquivos somos nós: respondendo "movido", o programa de origem apagaria os dele.
        // SAFETY: como em `passes`.
        if let Some(e) = unsafe { effect_fn.as_mut() } {
            *e = DROPEFFECT_NONE;
        }
        if let Some(d) = self.d.upgrade() {
            d.receive_files();
        }
        Ok(())
    }
}

fn files(info_data: &IDataObject) -> Vec<PathBuf> {
    let format_id = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    // SAFETY: a lista é lida antes de o meio ser solto, com buffers do tamanho que o Windows pediu.
    unsafe {
        let Ok(mut middle) = info_data.GetData(&format_id) else { return vec![] };
        let h = HDROP(middle.u.hGlobal.0);
        let v = (0..DragQueryFileW(h, u32::MAX, None))
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
                let n = DragQueryFileW(h, i, Some(&mut name)) as usize;
                PathBuf::from(String::from_utf16_lossy(&name[..n]))
            })
            .collect();
        ReleaseStgMedium(&mut middle);
        v
    }
}
