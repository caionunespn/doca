//! Flash drives and external disks: which are plugged in, and removing them safely.
use doca_i18n::{t, tf};
use doca_types::Drive;
use std::ffi::c_void;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPROPTYPE};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    BusTypeUsb, CreateFileW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS, THREAD_ERROR_MODE};
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use windows::Win32::System::IO::DeviceIoControl;
use windows_core::{Owned, HSTRING, PCWSTR};

/// With something in them: a card reader's empty letters stay out. A sleeping disk takes a while: call off the UI
/// thread.
pub fn drives() -> Vec<Drive> {
    // Without this, an empty reader makes Windows ask for a disk.
    let mut before = THREAD_ERROR_MODE::default();
    let _ = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, Some(&mut before)) };
    let there = unsafe { GetLogicalDrives() };
    let of_windows = std::env::var("SystemDrive").ok().and_then(|d| d.chars().next());
    let v = (0..26u8).filter(|i| there >> i & 1 == 1).map(|i| char::from(b'A' + i)).filter(|l| Some(*l) != of_windows).filter_map(drive).collect();
    let _ = unsafe { SetThreadErrorMode(before, None) };
    v
}

fn drive(letter: char) -> Option<Drive> {
    let root = HSTRING::from(format!(r"{letter}:\"));
    let external = match unsafe { GetDriveTypeW(&root) } {
        DRIVE_REMOVABLE => true,
        DRIVE_FIXED => is_usb(letter),
        _ => false,
    };
    if !external {
        return None;
    }
    let mut label = [0; 64];
    unsafe { GetVolumeInformationW(&root, Some(&mut label), None, None, None, None) }.ok()?;
    let label = String::from_utf16_lossy(&label[..label.iter().position(|c| *c == 0).unwrap_or(label.len())]);
    Some(Drive { letter, name: if label.trim().is_empty() { t("Disco removível").into() } else { label } })
}

/// Asks nothing of the disk's content, which is what lets it be opened without administrator rights.
fn open(path: &str) -> Option<Owned<HANDLE>> {
    let h = unsafe { CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok()?;
    Some(unsafe { Owned::new(h) })
}

fn ask<I, O: Default>(h: HANDLE, code: u32, request: Option<&I>) -> Option<O> {
    let (mut out, mut n) = (O::default(), 0);
    let size = if request.is_some() { size_of::<I>() as u32 } else { 0 };
    unsafe { DeviceIoControl(h, code, request.map(|r| r as *const I as *const c_void), size, Some(&mut out as *mut O as _), size_of::<O>() as u32, Some(&mut n), None) }.ok()?;
    Some(out)
}

fn is_usb(letter: char) -> bool {
    let request = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    open(&format!(r"\\.\{letter}:")).and_then(|h| ask::<_, STORAGE_DEVICE_DESCRIPTOR>(*h, IOCTL_STORAGE_QUERY_PROPERTY, Some(&request))).is_some_and(|d| d.BusType == BusTypeUsb)
}

fn number(path: &str) -> Option<(u32, u32)> {
    let n: STORAGE_DEVICE_NUMBER = ask::<(), _>(*open(path)?, IOCTL_STORAGE_GET_DEVICE_NUMBER, None)?;
    Some((n.DeviceType, n.DeviceNumber))
}

/// Writes what is missing and lets go of the whole device, like "Safely remove". Takes up to a few seconds.
pub fn eject(letter: char) -> Result<(), String> {
    let busy = || tf("Não deu para ejetar {}: algum programa ainda usa o que está nele.", &[&format!("{letter}:")]);
    let Some(device) = number(&format!(r"\\.\{letter}:")).and_then(device) else { return Err(busy()) };
    for turn in 0..3 {
        if turn > 0 {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        // With somewhere to write the reason, Windows doesn't show a window of its own.
        let (mut why, mut who) = (PNP_VETO_TYPE::default(), [0; 260]);
        if unsafe { CM_Request_Device_EjectW(device, Some(&mut why), Some(&mut who), 0) } == CR_SUCCESS && why == PNP_VETO_TYPE::default() {
            return Ok(());
        }
    }
    Err(busy())
}

/// What the person plugged in: from the disk with this number up, the first one that can leave.
fn device(which: (u32, u32)) -> Option<u32> {
    let path = interfaces().into_iter().find(|p| number(p) == Some(which))?;
    let (mut id, mut size, mut kind) = ([0u16; 200], 400, DEVPROPTYPE::default());
    let mut node = 0;
    unsafe {
        let r = CM_Get_Device_Interface_PropertyW(&HSTRING::from(path), &DEVPKEY_Device_InstanceId, &mut kind, Some(id.as_mut_ptr() as _), &mut size, 0);
        if r != CR_SUCCESS || CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
            return None;
        }
        for _ in 0..4 {
            let (mut can, mut size) = (0u32, 4);
            let read = CM_Get_DevNode_Registry_PropertyW(node, CM_DRP_CAPABILITIES, None, Some(&mut can as *mut u32 as _), &mut size, 0) == CR_SUCCESS;
            if read && can & (CM_DEVCAP_EJECTSUPPORTED.0 | CM_DEVCAP_REMOVABLE.0) != 0 {
                return Some(node);
            }
            let mut parent = 0;
            if CM_Get_Parent(&mut parent, node, 0) != CR_SUCCESS {
                return None;
            }
            node = parent;
        }
    }
    None
}

/// The path of each disk.
fn interfaces() -> Vec<String> {
    unsafe {
        let mut n = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut n, &GUID_DEVINTERFACE_DISK, None, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        let mut b = vec![0; n as usize];
        if CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_DISK, None, &mut b, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        several(&b)
    }
}

/// A list of strings, each with its zero.
pub fn several(b: &[u16]) -> Vec<String> {
    b.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disk_of_windows_stays_out_and_has_a_device() {
        let c = std::env::var("SystemDrive").unwrap().chars().next().unwrap();
        assert!(drives().iter().all(|d| d.letter != c));
        let disk = number(&format!(r"\\.\{c}:")).expect("the number of the system disk");
        assert!(interfaces().iter().any(|p| number(p) == Some(disk)), "its interface");
        assert_eq!(several(&[65, 66, 0, 67, 0, 0]), ["AB", "C"]);
    }

    #[test]
    fn a_letter_with_nothing_is_refused_right_away() {
        let there = unsafe { GetLogicalDrives() };
        let free = (0..26u8).rev().find(|i| there >> i & 1 == 0).map(|i| char::from(b'A' + i)).unwrap();
        let since = std::time::Instant::now();
        assert!(eject(free).is_err_and(|e| e.contains(&format!("{free}:"))));
        assert!(since.elapsed().as_millis() < 400, "without trying again");
        assert_eq!(drive(free), None);
    }
}
