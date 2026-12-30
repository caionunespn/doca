//! The charge of the Bluetooth devices, which Windows keeps in the device's properties.
use crate::drives::several;
use std::collections::HashMap;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPROPTYPE};
use windows::Win32::Foundation::DEVPROPKEY;
use windows_core::{w, GUID, HSTRING, PCWSTR};

/// The one the Settings app shows. It has no name in the Windows documentation.
const CHARGE: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };

/// From 0 to 100, by the id of `Device`. Only who says it.
pub fn charges() -> HashMap<String, u8> {
    let mut m = HashMap::new();
    // Headsets tell it to the calls service, under the first; mice, keyboards and pens, under the other two.
    for bus in [w!("BTHENUM"), w!("BTHLE"), w!("BTHLEDEVICE")] {
        for id in ids(bus) {
            let mut node = 0;
            if unsafe { CM_Locate_DevNodeW(&mut node, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
                continue;
            }
            if let (Some([charge @ 0..=100]), Some(b)) = (property::<1>(node, &CHARGE), property::<16>(node, &DEVPKEY_Device_ContainerId)) {
                m.insert(format!("{:?}", guid(b)), charge);
            }
        }
    }
    m
}

fn guid(b: [u8; 16]) -> GUID {
    let [a0, a1, a2, a3, b0, b1, c0, c1, rest @ ..] = b;
    GUID { data1: u32::from_le_bytes([a0, a1, a2, a3]), data2: u16::from_le_bytes([b0, b1]), data3: u16::from_le_bytes([c0, c1]), data4: rest }
}

fn ids(bus: PCWSTR) -> Vec<String> {
    let which = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut n = 0;
    unsafe {
        if CM_Get_Device_ID_List_SizeW(&mut n, bus, which) != CR_SUCCESS {
            return vec![];
        }
        let mut b = vec![0; n as usize];
        if CM_Get_Device_ID_ListW(bus, &mut b, which) != CR_SUCCESS {
            return vec![];
        }
        several(&b)
    }
}

fn property<const N: usize>(node: u32, key: &DEVPROPKEY) -> Option<[u8; N]> {
    let (mut b, mut n, mut kind) = ([0; N], N as u32, DEVPROPTYPE::default());
    let r = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(b.as_mut_ptr()), &mut n, 0) };
    (r == CR_SUCCESS && n as usize == N).then_some(b)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_container_is_written_like_the_device_id() {
        let g = windows_core::GUID::from_u128(0x01234567_89ab_cdef_0123_456789abcdef);
        assert_eq!(super::guid([0x67, 0x45, 0x23, 0x01, 0xab, 0x89, 0xef, 0xcd, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]), g);
        super::charges();
    }
}
