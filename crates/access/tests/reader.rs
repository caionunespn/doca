//! Reads a window off the screen the way a screen reader does, from another thread, and presses what it finds.
use doca_access::{attach, Finger, Kind, Part, View};
use smooth_shapes::rect;
use std::cell::RefCell;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local!(static PRESSED: RefCell<Vec<(u32, isize)>> = const { RefCell::new(vec![]) });

unsafe extern "system" fn receives(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_LBUTTONUP || m == WM_LBUTTONDOWN {
        PRESSED.with_borrow_mut(|v| v.push((m, l.0)));
    }
    DefWindowProcW(h, m, w, l)
}

/// The name and the kind of each part, after pressing the button and moving the slider.
unsafe fn read(window: isize) -> Result<Vec<(String, UIA_CONTROLTYPE_ID)>> {
    CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let root = uia.ElementFromHandle(HWND(window as _))?;
    let all = root.FindAll(TreeScope_Children, &uia.ControlViewCondition()?)?;
    let mut v = vec![(root.CurrentName()?.to_string(), root.CurrentControlType()?)];
    for i in 0..all.Length()? {
        let e = all.GetElement(i)?;
        v.push((e.CurrentName()?.to_string(), e.CurrentControlType()?));
        match e.CurrentName()?.to_string().as_str() {
            "Limpar" => e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()?,
            "Volume" => {
                let r = e.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId)?;
                assert_eq!(r.CurrentValue()?, 40.0);
                r.SetValue(100.0)?;
            }
            "Escuro" => assert!(e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?.CurrentIsSelected()?.as_bool()),
            _ => {}
        }
    }
    Ok(v)
}

#[test]
fn a_reader_finds_the_parts_and_presses_them() -> Result<()> {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(receives), lpszClassName: w!("DocaLeitorTeste"), ..Default::default() };
        RegisterClassW(&c);
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, c.lpszClassName, w!("Teste"), WS_POPUP, -9000, 0, 300, 200, None, None, None, None)?;
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        attach(window, Finger::Drags, || {
            let parts = vec![
                Part::new(Kind::Title, "Copiados", rect(0.0, 0.0, 300.0, 30.0)),
                Part::new(Kind::Button, "Limpar", rect(10.0, 40.0, 100.0, 20.0)),
                Part::new(Kind::Slider(0.4), "Volume", rect(10.0, 70.0, 101.0, 20.0)),
                Part::new(Kind::Choice(true), "Escuro", rect(10.0, 100.0, 100.0, 20.0)),
            ];
            Some(View { title: "Área de teste".into(), parts, focus: Some(1) })
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let h = window.0 as isize;
        std::thread::spawn(move || _ = tx.send(read(h)));
        let mut read = None;
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut m = MSG::default();
        while std::time::Instant::now() < end && (read.is_none() || PRESSED.with_borrow(|v| v.len() < 4)) {
            read = read.or_else(|| rx.try_recv().ok());
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let found = read.expect("the reader didn't answer")?;
        let expected = [
            ("Área de teste", UIA_WindowControlTypeId),
            ("Copiados", UIA_HeaderControlTypeId),
            ("Limpar", UIA_ButtonControlTypeId),
            ("Volume", UIA_SliderControlTypeId),
            ("Escuro", UIA_RadioButtonControlTypeId),
        ];
        assert_eq!(found.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), expected.map(|e| e.0));
        assert_eq!((found[2].1, found[3].1, found[4].1), (expected[2].1, expected[3].1, expected[4].1));
        let at = |x: isize, y: isize| y << 16 | x;
        let (down, up) = (WM_LBUTTONDOWN, WM_LBUTTONUP);
        PRESSED.with_borrow(|v| assert_eq!(*v, [(down, at(60, 50)), (up, at(60, 50)), (down, at(110, 80)), (up, at(110, 80))]));
        DestroyWindow(window)?;
    }
    Ok(())
}
