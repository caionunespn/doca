//! Dragging the capture to another program without creating a file: the receiver asks for the bytes, and they come
//! from memory.
use crate::area::{global, CF_DIB};
use crate::capture::Capture;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY, DROPEFFECT_NONE};
use windows::Win32::UI::Shell::*;

impl Capture {
    /// On the UI thread, with the mouse button down: only returns when it is released. Returns whether anyone received
    /// it.
    pub fn drag(self: &Arc<Self>, window: HWND) -> bool {
        unsafe { SHDoDragDrop(Some(window), &self.info_data(), None::<&IDropSource>, DROPEFFECT_COPY) }.is_ok_and(|e| e != DROPEFFECT_NONE)
    }

    #[doc(hidden)]
    pub fn info_data(self: &Arc<Self>) -> IDataObject {
        let n = |s| unsafe { RegisterClipboardFormatW(s) } as u16;
        InfoData { c: self.clone(), descriptor: n(CFSTR_FILEDESCRIPTORW), contents: n(CFSTR_FILECONTENTS), png: n(w!("PNG")) }.into()
    }
}

#[implement(IDataObject)]
struct InfoData {
    c: Arc<Capture>,
    descriptor: u16,
    contents: u16,
    png: u16,
}

impl InfoData {
    fn formats(&self) -> Vec<FORMATETC> {
        // The file first: it is what a folder and a browser understand.
        let mut v = vec![(self.descriptor, -1), (self.contents, 0), (self.png, -1)];
        v.extend(self.c.dib.is_some().then_some((CF_DIB as u16, -1)));
        v.into_iter().map(|(f, lindex)| FORMATETC { cfFormat: f, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex, tymed: TYMED_HGLOBAL.0 as u32 }).collect()
    }
    fn has(&self, f: *const FORMATETC) -> HRESULT {
        // SAFETY: OLE passes one of its requests, valid during the call.
        let Some(f) = (unsafe { f.as_ref() }) else { return E_INVALIDARG };
        if !self.formats().iter().any(|t| t.cfFormat == f.cfFormat) {
            DV_E_FORMATETC
        } else if f.dwAspect != DVASPECT_CONTENT.0 {
            DV_E_DVASPECT
        } else if f.tymed & TYMED_HGLOBAL.0 as u32 == 0 {
            DV_E_TYMED
        } else if f.lindex > 0 {
            DV_E_LINDEX
        } else {
            S_OK
        }
    }
    fn description(&self) -> FILEGROUPDESCRIPTORW {
        let mut d = FILEDESCRIPTORW { dwFlags: (FD_UNICODE.0 | FD_FILESIZE.0) as u32, nFileSizeLow: self.c.png.len() as u32, ..Default::default() };
        let mut name = [0u16; 260];
        self.c.name.encode_utf16().take(259).zip(&mut name).for_each(|(c, n)| *n = c);
        d.cFileName = name;
        FILEGROUPDESCRIPTORW { cItems: 1, fgd: [d] }
    }
}

impl IDataObject_Impl for InfoData_Impl {
    fn GetData(&self, f: *const FORMATETC) -> Result<STGMEDIUM> {
        self.has(f).ok()?;
        // SAFETY: `has` already refused the null pointer.
        let format_id = unsafe { (*f).cfFormat };
        let h = if format_id == self.descriptor {
            let d = self.description();
            // SAFETY: a packed structure, with no padding between fields.
            global(&[unsafe { std::slice::from_raw_parts(&d as *const _ as *const u8, size_of_val(&d)) }])?
        } else if format_id == CF_DIB as u16 {
            global(&[self.c.dib.as_deref().ok_or(Error::from(DV_E_FORMATETC))?])?
        } else {
            global(&[&self.c.png])?
        };
        Ok(STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: h }, pUnkForRelease: Default::default() })
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn QueryGetData(&self, f: *const FORMATETC) -> HRESULT {
        self.has(f)
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, dest: *mut FORMATETC) -> HRESULT {
        // SAFETY: as in `has`.
        if let Some(p) = unsafe { dest.as_mut() } {
            p.ptd = std::ptr::null_mut();
        }
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        unsafe { SHCreateStdEnumFmtEtc(&self.formats()) }
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::ReleaseStgMedium;

    #[test]
    fn delivers_the_file_and_the_image() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let c = Arc::new(crate::capture::tests::with_text("arrastar"));
        let d = c.info_data();
        let mut everything = [FORMATETC::default(); 8];
        let mut n = 0;
        let read = |f: &FORMATETC| unsafe {
            let mut m = d.GetData(f).unwrap();
            let h = m.u.hGlobal;
            let v = std::slice::from_raw_parts(GlobalLock(h) as *const u8, GlobalSize(h)).to_vec();
            let _ = GlobalUnlock(h);
            ReleaseStgMedium(&mut m);
            v
        };
        unsafe { d.EnumFormatEtc(DATADIR_GET.0 as u32).unwrap().Next(&mut everything, Some(&mut n)).ok().unwrap_or(()) };
        assert_eq!(n, 4);
        assert!(everything[..4].iter().all(|f| unsafe { d.QueryGetData(f) } == S_OK));
        let description = read(&everything[0]);
        assert_eq!((description.len() >= 596, u32::from_le_bytes(description[72..76].try_into().unwrap())), (true, c.png.len() as u32));
        let name: Vec<u16> = description[76..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
        assert_eq!(String::from_utf16(&name).unwrap(), c.name);
        assert!(read(&everything[1]).starts_with(&c.png) && read(&everything[2]).starts_with(&c.png) && read(&everything[3]).starts_with(c.dib.as_ref().unwrap()));
        let refuses = |f: FORMATETC| unsafe { d.QueryGetData(&f) }.is_err();
        assert!(refuses(FORMATETC { cfFormat: 15, ..everything[0] }) && refuses(FORMATETC { tymed: TYMED_ISTREAM.0 as u32, ..everything[1] }) && refuses(FORMATETC { lindex: 1, ..everything[1] }));
        // With nobody holding it, the image is erased.
        drop(d);
        assert_eq!(Arc::strong_count(&c), 1);
    }
}
