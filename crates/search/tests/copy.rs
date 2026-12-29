//! Copies in a window station private to this process, which has its own clipboard: the person's doesn't change.
use doca_types::{Hit, HitKind};
use std::ffi::c_void;
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows_core::PCWSTR;

windows_core::link!("user32.dll" "system" fn CreateWindowStationW(name: PCWSTR, options: u32, access: u32, security: *const c_void) -> *mut c_void);
windows_core::link!("user32.dll" "system" fn SetProcessWindowStation(station: *mut c_void) -> i32);

#[test]
fn a_sum_copies_its_result() {
    unsafe {
        const WINSTA_ALL_ACCESS: u32 = 0x37f;
        let station = CreateWindowStationW(PCWSTR::null(), 0, WINSTA_ALL_ACCESS, std::ptr::null());
        if station.is_null() || SetProcessWindowStation(station) == 0 {
            eprintln!("without its own window station, the test copies nothing");
            return;
        }
        doca_search::open(&Hit { id: "conta".into(), title: "1.234,5".into(), detail: String::new(), kind: HitKind::Calc, icon: None }).unwrap();
        OpenClipboard(None).unwrap();
        let m = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).unwrap().0);
        assert_eq!(PCWSTR(GlobalLock(m) as *const u16).to_string().unwrap(), "1.234,5");
        let _ = GlobalUnlock(m);
        CloseClipboard().unwrap();
        assert_eq!(doca_search::clip_item().as_deref(), Some("1.234,5"));
        println!("copied");
    }
}
