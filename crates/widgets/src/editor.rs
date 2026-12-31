//! The writing field of the notes: Windows' own, which already has emoji, Japanese keyboard, undo and screen reader.
//! It only exists while someone writes.
use smooth_shapes::color::{Color, Palette};
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

const SAVE: usize = 1;
/// After the last letter.
const WAIT: u32 = 500;

struct Inside {
    field: HWND,
    paper: HBRUSH,
    font: HFONT,
    colors: (COLORREF, COLORREF),
    /// The text, and whether it was the last time.
    said: Rc<dyn Fn(String, bool)>,
}

pub struct Editor(HWND);

fn gdi(c: Color) -> COLORREF {
    let b = |v: f32| (v * 255.0).round() as u32;
    COLORREF(b(c.r) | b(c.g) << 8 | b(c.b) << 16)
}

impl Editor {
    /// Over `at`, on screen, in pixels.
    pub fn open(at: RECT, k: f32, face: &str, p: &Palette, name: &str, text: &str, said: Rc<dyn Fn(String, bool)>) -> Result<Editor> {
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let class_name = w!("DocaNota");
            let c = WNDCLASSW { lpfnWndProc: Some(receives), hInstance: inst, lpszClassName: class_name, hCursor: LoadCursorW(None, IDC_IBEAM)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let (w, h) = (at.right - at.left, at.bottom - at.top);
            let window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, class_name, &HSTRING::from(name), WS_POPUP, at.left, at.top, w, h, None, None, Some(inst), None)?;
            let dark = BOOL::from(p.dark);
            let _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
            let m = (8.0 * k) as i32;
            let styles = WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32);
            let field = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), &HSTRING::from(text.replace('\n', "\r\n")), styles, m, m, w - 2 * m, h - 2 * m, Some(window), None, Some(inst), None)
                .inspect_err(|_| _ = DestroyWindow(window))?;
            let font = CreateFontW(-(13.0 * k).round() as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, &HSTRING::from(face));
            SendMessageW(field, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            SendMessageW(field, EM_SETLIMITTEXT, Some(WPARAM(crate::notes::LONGEST)), None);
            let colors = (gdi(p.text), gdi(p.solid));
            let d = Box::new(Inside { field, paper: CreateSolidBrush(colors.1), font, colors, said });
            SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(d) as isize);
            let _ = SetWindowSubclass(field, Some(keys), 1, 0);
            let _ = ShowWindow(window, SW_SHOW);
            let _ = SetForegroundWindow(window);
            let _ = SetFocus(Some(field));
            let end = GetWindowTextLengthW(field);
            SendMessageW(field, EM_SETSEL, Some(WPARAM(end as usize)), Some(LPARAM(end as isize)));
            Ok(Editor(window))
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(Some(self.0)).as_bool() {
                // It saves what was written since the last time, and destroys itself.
                SendMessageW(self.0, WM_CLOSE, None, None);
            }
        }
    }
}

unsafe extern "system" fn keys(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    match m {
        WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => {
            let _ = PostMessageW(GetParent(h).ok(), WM_CLOSE, WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
        // Without its beep.
        WM_CHAR if w.0 == VK_ESCAPE.0 as usize => return LRESULT(0),
        WM_KEYDOWN if w.0 == b'A' as usize && GetKeyState(VK_CONTROL.0 as i32) < 0 => {
            return SendMessageW(h, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
        WM_NCDESTROY => _ = RemoveWindowSubclass(h, Some(keys), 1),
        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}

unsafe extern "system" fn receives(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Inside;
    let Some(d) = p.as_ref() else { return DefWindowProcW(h, m, w, l) };
    let written = || {
        let mut b = vec![0u16; GetWindowTextLengthW(d.field) as usize + 1];
        let n = GetWindowTextW(d.field, &mut b).max(0) as usize;
        String::from_utf16_lossy(&b[..n])
    };
    match m {
        WM_COMMAND if (w.0 >> 16) as u32 == EN_CHANGE => _ = SetTimer(Some(h), SAVE, WAIT, None),
        WM_TIMER if w.0 == SAVE => {
            let _ = KillTimer(Some(h), SAVE);
            (d.said)(written(), false);
        }
        WM_CTLCOLOREDIT => {
            let dc = HDC(w.0 as _);
            SetTextColor(dc, d.colors.0);
            SetBkColor(dc, d.colors.1);
            return LRESULT(d.paper.0 as isize);
        }
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            FillRect(HDC(w.0 as _), &r, d.paper);
            return LRESULT(1);
        }
        // Somewhere else was clicked.
        WM_ACTIVATE if w.0 & 0xffff == WA_INACTIVE as usize => _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)),
        WM_CLOSE => {
            (d.said)(written(), true);
            let _ = DestroyWindow(h);
            return LRESULT(0);
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            let d = Box::from_raw(p);
            let _ = DeleteObject(d.paper.into());
            let _ = DeleteObject(d.font.into());
        }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn closed_right_after_a_letter_it_still_saves() {
        let said = Rc::new(RefCell::new(vec![]));
        let s = said.clone();
        let off = RECT { left: -9000, top: 0, right: -8800, bottom: 100 };
        let palette = Palette::new(true, Color::read("#dc1f3a").unwrap(), 0.8);
        let e = Editor::open(off, 1.0, "Segoe UI", &palette, "Notas", "um", Rc::new(move |t, last| s.borrow_mut().push((t, last)))).unwrap();
        unsafe {
            let field = GetWindow(e.0, GW_CHILD).unwrap();
            SendMessageW(field, WM_CHAR, Some(WPARAM(b'a' as usize)), None);
        }
        drop(e);
        assert_eq!(*said.borrow(), [("uma".to_string(), true)]);
    }
}
