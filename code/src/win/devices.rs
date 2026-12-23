//! Detection through SetupAPI, Configuration Manager and storage IOCTLs.
//! No administrator rights required.
use super::{from_wide, wide};
use anyhow::{bail, Result};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use tetherlock_core::model::{parse_vid_pid, serial_from_instance_id, UsbDevice, Volume};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    BusTypeUsb, CreateFileW, GetLogicalDrives, GetVolumeInformationW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Ioctl::*;
use windows_sys::Win32::System::IO::DeviceIoControl;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Access 0 is enough for property queries.
fn open(path: &[u16]) -> Option<Handle> {
    let h = unsafe { CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) };
    (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
}

fn ioctl(h: &Handle, code: u32, input: *const u8, in_len: usize, out: &mut [u64]) -> bool {
    let mut got = 0u32;
    unsafe {
        DeviceIoControl(h.0, code, input.cast(), in_len as u32, out.as_mut_ptr().cast(), (out.len() * 8) as u32, &mut got, null_mut()) != 0
    }
}

fn disk_number(h: &Handle) -> Option<u32> {
    let mut out = [0u64; 4];
    if !ioctl(h, IOCTL_STORAGE_GET_DEVICE_NUMBER, null(), 0, &mut out) {
        return None;
    }
    let n = unsafe { &*(out.as_ptr() as *const STORAGE_DEVICE_NUMBER) };
    Some(n.DeviceNumber)
}

struct Descriptor {
    usb: bool,
    removable: bool,
    vendor: String,
    product: String,
}

fn descriptor(h: &Handle) -> Option<Descriptor> {
    let mut query: STORAGE_PROPERTY_QUERY = unsafe { zeroed() };
    query.PropertyId = StorageDeviceProperty;
    query.QueryType = PropertyStandardQuery;
    let mut out = [0u64; 128];
    if !ioctl(h, IOCTL_STORAGE_QUERY_PROPERTY, (&query as *const STORAGE_PROPERTY_QUERY).cast(), size_of::<STORAGE_PROPERTY_QUERY>(), &mut out) {
        return None;
    }
    let d = unsafe { &*(out.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
    let bytes = unsafe { std::slice::from_raw_parts(out.as_ptr() as *const u8, out.len() * 8) };
    let text = |offset: u32| {
        let o = offset as usize;
        if o == 0 || o >= bytes.len() {
            return String::new();
        }
        let s: Vec<u8> = bytes[o..].iter().copied().take_while(|&b| b != 0).collect();
        String::from_utf8_lossy(&s).trim().to_string()
    };
    Some(Descriptor {
        usb: d.BusType == BusTypeUsb,
        removable: d.RemovableMedia != 0,
        vendor: text(d.VendorIdOffset),
        product: text(d.ProductIdOffset),
    })
}

fn capacity(h: &Handle) -> u64 {
    let mut out = [0u64; 32];
    // DISK_GEOMETRY (24 bytes) followed by DiskSize.
    if ioctl(h, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, null(), 0, &mut out) { out[3] } else { 0 }
}

fn device_id(node: u32) -> Option<String> {
    let mut buf = [0u16; 512];
    let r = unsafe { CM_Get_Device_IDW(node, buf.as_mut_ptr(), buf.len() as u32, 0) };
    (r == CR_SUCCESS).then(|| from_wide(&buf))
}

/// Walks the PnP tree from the disk up to the physical USB device.
fn usb_parent(mut node: u32) -> Option<String> {
    for _ in 0..6 {
        let id = device_id(node)?;
        let up = id.to_ascii_uppercase();
        if up.starts_with("USB\\VID_") && !up.contains("&MI_") {
            return Some(id);
        }
        let mut parent = 0u32;
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
            break;
        }
        node = parent;
    }
    None
}

fn volumes_by_disk() -> Vec<(u32, Volume)> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u8 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i) as char;
        let Some(h) = open(&wide(format!("\\\\.\\{letter}:"))) else { continue };
        let Some(number) = disk_number(&h) else { continue };
        drop(h);
        let root = format!("{letter}:\\");
        let (mut label, mut fs) = ([0u16; 261], [0u16; 261]);
        unsafe {
            GetVolumeInformationW(wide(&root).as_ptr(), label.as_mut_ptr(), 261, null_mut(), null_mut(), null_mut(), fs.as_mut_ptr(), 261)
        };
        out.push((number, Volume { root, label: from_wide(&label), filesystem: from_wide(&fs) }));
    }
    out
}

struct DevList(HDEVINFO);
impl Drop for DevList {
    fn drop(&mut self) {
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

/// Test simulation (`simulate` feature only, never in release builds).
#[cfg(feature = "simulate")]
pub fn list() -> Result<Vec<UsbDevice>> {
    let p = super::data_dir()?.join("sim.json");
    Ok(std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
}

#[cfg(feature = "simulate")]
pub fn node_state(instance_id: &str) -> Node {
    match list() {
        Ok(l) if l.iter().any(|d| d.instance_id == instance_id) => Node::Present,
        Ok(_) => Node::Gone,
        Err(_) => Node::Error,
    }
}

/// Lists the USB disks present.
#[cfg(not(feature = "simulate"))]
pub fn list() -> Result<Vec<UsbDevice>> {
    let guid = GUID_DEVINTERFACE_DISK;
    let set = unsafe { SetupDiGetClassDevsW(&guid, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) };
    if set == -1 {
        bail!("Device enumeration failed");
    }
    let set = DevList(set);
    let volumes = volumes_by_disk();
    let mut out = Vec::new();
    for index in 0..128 {
        let mut iface: SP_DEVICE_INTERFACE_DATA = unsafe { zeroed() };
        iface.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        if unsafe { SetupDiEnumDeviceInterfaces(set.0, null(), &guid, index, &mut iface) } == 0 {
            break;
        }
        let mut info: SP_DEVINFO_DATA = unsafe { zeroed() };
        info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        let mut buf = [0u64; 256];
        let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        unsafe { (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
        let ok = unsafe { SetupDiGetDeviceInterfaceDetailW(set.0, &iface, detail, (buf.len() * 8) as u32, null_mut(), &mut info) };
        if ok == 0 {
            continue;
        }
        // The path starts after cbSize (4 bytes) and is zero terminated.
        let path = unsafe {
            let p = (buf.as_ptr() as *const u8).add(4) as *const u16;
            let mut n = 0;
            while n < 1000 && *p.add(n) != 0 {
                n += 1;
            }
            std::slice::from_raw_parts(p, n + 1)
        };
        let Some(h) = open(path) else { continue };
        let Some(d) = descriptor(&h) else { continue };
        if !d.usb {
            continue;
        }
        let Some(instance_id) = usb_parent(info.DevInst) else { continue };
        let Some((vid, pid)) = parse_vid_pid(&instance_id) else { continue };
        let number = disk_number(&h);
        out.push(UsbDevice {
            vendor: d.vendor,
            product: d.product,
            serial: serial_from_instance_id(&instance_id),
            vid,
            pid,
            capacity: capacity(&h),
            instance_id,
            removable: d.removable,
            volumes: volumes.iter().filter(|(n, _)| Some(*n) == number).map(|(_, v)| v.clone()).collect(),
        });
    }
    Ok(out)
}

pub enum Node {
    Present,
    Ejected,
    Gone,
    Error,
}

/// State of the physical USB device. After "Safely Remove" the node stays
/// with problem 47; it only disappears when unplugged.
#[cfg(not(feature = "simulate"))]
pub fn node_state(instance_id: &str) -> Node {
    let mut node = 0u32;
    let id = wide(instance_id);
    match unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) } {
        CR_SUCCESS => {}
        CR_NO_SUCH_DEVNODE => return Node::Gone,
        _ => return Node::Error,
    }
    let (mut status, mut problem) = (0u32, 0u32);
    match unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) } {
        CR_SUCCESS if problem == CM_PROB_HELD_FOR_EJECT => Node::Ejected,
        CR_SUCCESS => Node::Present,
        CR_NO_SUCH_DEVNODE => Node::Gone,
        _ => Node::Error,
    }
}

pub fn dump() -> Result<()> {
    let dir = super::data_dir()?;
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("devices.json"), serde_json::to_string_pretty(&list()?)?)?;
    Ok(())
}
