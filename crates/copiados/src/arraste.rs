//! Arrastar a captura para outro programa sem criar arquivo: quem recebe pede os bytes, e eles vêm da memória.
use crate::area::{global, CF_DIB};
use crate::captura::Captura;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY, DROPEFFECT_NONE};
use windows::Win32::UI::Shell::*;

impl Captura {
    /// Na thread da interface, com o botão do mouse apertado: só volta quando ele sobe. Devolve se alguém a recebeu.
    pub fn arrastar(self: &Arc<Self>, janela: HWND) -> bool {
        unsafe { SHDoDragDrop(Some(janela), &self.dados(), None::<&IDropSource>, DROPEFFECT_COPY) }.is_ok_and(|e| e != DROPEFFECT_NONE)
    }

    #[doc(hidden)]
    pub fn dados(self: &Arc<Self>) -> IDataObject {
        let n = |s| unsafe { RegisterClipboardFormatW(s) } as u16;
        Dados { c: self.clone(), descritor: n(CFSTR_FILEDESCRIPTORW), conteudo: n(CFSTR_FILECONTENTS), png: n(w!("PNG")) }.into()
    }
}

#[implement(IDataObject)]
struct Dados {
    c: Arc<Captura>,
    descritor: u16,
    conteudo: u16,
    png: u16,
}

impl Dados {
    fn formatos(&self) -> Vec<FORMATETC> {
        // O arquivo primeiro: é o que uma pasta e um navegador entendem.
        let mut v = vec![(self.descritor, -1), (self.conteudo, 0), (self.png, -1)];
        v.extend(self.c.dib.is_some().then_some((CF_DIB as u16, -1)));
        v.into_iter().map(|(f, lindex)| FORMATETC { cfFormat: f, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex, tymed: TYMED_HGLOBAL.0 as u32 }).collect()
    }
    fn tem(&self, f: *const FORMATETC) -> HRESULT {
        // SAFETY: o OLE passa um pedido dele, válido durante a chamada.
        let Some(f) = (unsafe { f.as_ref() }) else { return E_INVALIDARG };
        if !self.formatos().iter().any(|t| t.cfFormat == f.cfFormat) {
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
    fn descricao(&self) -> FILEGROUPDESCRIPTORW {
        let mut d = FILEDESCRIPTORW { dwFlags: (FD_UNICODE.0 | FD_FILESIZE.0) as u32, nFileSizeLow: self.c.png.len() as u32, ..Default::default() };
        let mut nome = [0u16; 260];
        self.c.nome.encode_utf16().take(259).zip(&mut nome).for_each(|(c, n)| *n = c);
        d.cFileName = nome;
        FILEGROUPDESCRIPTORW { cItems: 1, fgd: [d] }
    }
}

impl IDataObject_Impl for Dados_Impl {
    fn GetData(&self, f: *const FORMATETC) -> Result<STGMEDIUM> {
        self.tem(f).ok()?;
        // SAFETY: `tem` já recusou o ponteiro nulo.
        let formato = unsafe { (*f).cfFormat };
        let h = if formato == self.descritor {
            let d = self.descricao();
            // SAFETY: uma estrutura compacta, sem folga entre os campos.
            global(&[unsafe { std::slice::from_raw_parts(&d as *const _ as *const u8, size_of_val(&d)) }])?
        } else if formato == CF_DIB as u16 {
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
        self.tem(f)
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, para: *mut FORMATETC) -> HRESULT {
        // SAFETY: como em `tem`.
        if let Some(p) = unsafe { para.as_mut() } {
            p.ptd = std::ptr::null_mut();
        }
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumFormatEtc(&self, direcao: u32) -> Result<IEnumFORMATETC> {
        if direcao != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        unsafe { SHCreateStdEnumFmtEtc(&self.formatos()) }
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
mod testes {
    use super::*;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::ReleaseStgMedium;

    #[test]
    fn entrega_o_arquivo_e_a_imagem() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let c = Arc::new(crate::captura::testes::com_texto("arrastar"));
        let d = c.dados();
        let mut todos = [FORMATETC::default(); 8];
        let mut n = 0;
        let ler = |f: &FORMATETC| unsafe {
            let mut m = d.GetData(f).unwrap();
            let h = m.u.hGlobal;
            let v = std::slice::from_raw_parts(GlobalLock(h) as *const u8, GlobalSize(h)).to_vec();
            let _ = GlobalUnlock(h);
            ReleaseStgMedium(&mut m);
            v
        };
        unsafe { d.EnumFormatEtc(DATADIR_GET.0 as u32).unwrap().Next(&mut todos, Some(&mut n)).ok().unwrap_or(()) };
        assert_eq!(n, 4);
        assert!(todos[..4].iter().all(|f| unsafe { d.QueryGetData(f) } == S_OK));
        let descricao = ler(&todos[0]);
        assert_eq!((descricao.len() >= 596, u32::from_le_bytes(descricao[72..76].try_into().unwrap())), (true, c.png.len() as u32));
        let nome: Vec<u16> = descricao[76..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
        assert_eq!(String::from_utf16(&nome).unwrap(), c.nome);
        assert!(ler(&todos[1]).starts_with(&c.png) && ler(&todos[2]).starts_with(&c.png) && ler(&todos[3]).starts_with(c.dib.as_ref().unwrap()));
        let recusa = |f: FORMATETC| unsafe { d.QueryGetData(&f) }.is_err();
        assert!(recusa(FORMATETC { cfFormat: 15, ..todos[0] }) && recusa(FORMATETC { tymed: TYMED_ISTREAM.0 as u32, ..todos[1] }) && recusa(FORMATETC { lindex: 1, ..todos[1] }));
        // Sem ninguém segurando, a imagem é apagada.
        drop(d);
        assert_eq!(Arc::strong_count(&c), 1);
    }
}
