//! USB disk detection for Linux (sysfs) and macOS (ioreg). The functions only
//! read what they are given, so they are tested on any platform.
use crate::model::{UsbDevice, Volume};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A mounted filesystem.
#[derive(Debug, Clone, PartialEq)]
pub struct Mount {
    pub device: String,
    pub path: String,
    pub filesystem: String,
}

/// Parses `/proc/mounts`, where spaces are written as `\040`.
pub fn linux_mounts(text: &str) -> Vec<Mount> {
    let plain = |s: &str| s.replace("\\040", " ").replace("\\011", "\t").replace("\\012", "\n").replace("\\134", "\\");
    text.lines()
        .filter_map(|line| {
            let mut f = line.split_whitespace();
            Some(Mount { device: plain(f.next()?), path: plain(f.next()?), filesystem: f.next()?.to_string() })
        })
        .collect()
}

/// Parses the output of macOS `mount`: "/dev/disk4s1 on /Volumes/KEY (msdos, local)".
pub fn mac_mounts(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(|line| {
            let (device, rest) = line.split_once(" on ")?;
            let (path, options) = rest.rsplit_once(" (")?;
            let filesystem = options.split([',', ')']).next()?.to_string();
            Some(Mount { device: device.to_string(), path: path.to_string(), filesystem })
        })
        .collect()
}

fn volumes(names: &[String], mounts: &[Mount]) -> Vec<Volume> {
    mounts
        .iter()
        .filter(|m| names.iter().any(|n| m.device == format!("/dev/{n}")))
        .map(|m| Volume {
            root: m.path.clone(),
            label: Path::new(&m.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            filesystem: m.filesystem.clone(),
        })
        .collect()
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// "path|vvvv:pppp|serial": enough to notice that the same device is still there.
fn linux_id(usb: &Path) -> String {
    format!("{}|{}:{}|{}", usb.display(), read(usb, "idVendor"), read(usb, "idProduct"), read(usb, "serial"))
}

pub fn linux_present(instance_id: &str) -> std::io::Result<bool> {
    let usb = PathBuf::from(instance_id.split('|').next().unwrap_or_default());
    Ok(usb.join("idVendor").try_exists()? && linux_id(&usb) == instance_id)
}

/// Lists USB disks. `sys` is `/sys`.
pub fn linux_scan(sys: &Path, mounts: &[Mount]) -> std::io::Result<Vec<UsbDevice>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(sys.join("block"))?.flatten() {
        let disk = entry.file_name().to_string_lossy().into_owned();
        if !disk.starts_with("sd") {
            continue;
        }
        let Ok(block) = std::fs::canonicalize(entry.path()) else { continue };
        let Some(usb) = block.ancestors().find(|p| p.join("idVendor").is_file()) else { continue };
        let hex = |f: &str| u16::from_str_radix(&read(usb, f), 16).unwrap_or(0);
        // The disk itself and its partitions ("sda1").
        let mut names = vec![disk.clone()];
        names.extend(std::fs::read_dir(&block)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with(&disk)));
        out.push(UsbDevice {
            vendor: read(usb, "manufacturer"),
            product: read(usb, "product"),
            serial: read(usb, "serial"),
            vid: hex("idVendor"),
            pid: hex("idProduct"),
            capacity: read(&block, "size").parse::<u64>().unwrap_or(0) * 512,
            instance_id: linux_id(usb),
            removable: read(&block, "removable") == "1",
            volumes: volumes(&names, mounts),
        });
    }
    Ok(out)
}

/// Parses `ioreg -a -r -c IOUSBHostDevice -l`.
pub fn mac_scan(ioreg: &[u8], mounts: &[Mount]) -> Result<Vec<UsbDevice>, plist::Error> {
    let mut out = Vec::new();
    // No USB device at all gives empty output.
    if ioreg.iter().all(u8::is_ascii_whitespace) {
        return Ok(out);
    }
    let root: plist::Value = plist::from_bytes(ioreg)?;
    visit(&root, mounts, &mut HashSet::new(), &mut out);
    Ok(out)
}

/// True while the USB device is plugged in, even after its disk was ejected.
pub fn mac_present(ioreg: &[u8], instance_id: &str) -> Result<bool, plist::Error> {
    fn find(node: &plist::Value, id: &str) -> bool {
        node.as_dictionary().and_then(mac_id).as_deref() == Some(id) || children(node).into_iter().any(|c| find(c, id))
    }
    if ioreg.iter().all(u8::is_ascii_whitespace) {
        return Ok(false);
    }
    Ok(find(&plist::from_bytes(ioreg)?, instance_id))
}

/// "location|vvvv:pppp|serial" for a dictionary that describes a USB device.
fn mac_id(d: &plist::Dictionary) -> Option<String> {
    let number = |k: &str| d.get(k).and_then(|v| v.as_unsigned_integer());
    let (vid, pid) = (number("idVendor")?, number("idProduct")?);
    Some(format!("{}|{vid:04x}:{pid:04x}|{}", number("locationID").unwrap_or(0), mac_text(d, ["USB Serial Number", "kUSBSerialNumberString"])))
}

fn mac_text(d: &plist::Dictionary, keys: [&str; 2]) -> String {
    keys.iter().find_map(|k| d.get(k).and_then(|v| v.as_string())).unwrap_or_default().trim().to_string()
}

fn children(node: &plist::Value) -> Vec<&plist::Value> {
    match node {
        plist::Value::Array(a) => a.iter().collect(),
        plist::Value::Dictionary(d) => d.get("IORegistryEntryChildren").and_then(|c| c.as_array()).map(|a| a.iter().collect()).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Disk names and size below a device, not crossing into another USB device.
fn disks(node: &plist::Value, names: &mut Vec<String>, size: &mut u64) {
    for child in children(node) {
        let Some(d) = child.as_dictionary() else { continue };
        if d.contains_key("idVendor") && d.contains_key("idProduct") && d.contains_key("locationID") {
            continue;
        }
        if let Some(name) = d.get("BSD Name").and_then(|v| v.as_string()) {
            names.push(name.to_string());
            // The first whole disk is the drive itself.
            if *size == 0 && d.get("Whole").and_then(|v| v.as_boolean()) == Some(true) {
                *size = d.get("Size").and_then(|v| v.as_unsigned_integer()).unwrap_or(0);
            }
        }
        disks(child, names, size);
    }
}

fn visit(node: &plist::Value, mounts: &[Mount], seen: &mut HashSet<String>, out: &mut Vec<UsbDevice>) {
    if let Some(d) = node.as_dictionary() {
        let number = |k: &str| d.get(k).and_then(|v| v.as_unsigned_integer());
        if let (Some(vid), Some(pid), Some(id)) = (number("idVendor"), number("idProduct"), mac_id(d)) {
            let (mut names, mut size) = (Vec::new(), 0);
            disks(node, &mut names, &mut size);
            if !names.is_empty() && seen.insert(id.clone()) {
                out.push(UsbDevice {
                    vendor: mac_text(d, ["USB Vendor Name", "kUSBVendorString"]),
                    product: mac_text(d, ["USB Product Name", "kUSBProductString"]),
                    serial: mac_text(d, ["USB Serial Number", "kUSBSerialNumberString"]),
                    vid: vid as u16,
                    pid: pid as u16,
                    capacity: size,
                    instance_id: id,
                    removable: true,
                    volumes: volumes(&names, mounts),
                });
            }
        }
    }
    for child in children(node) {
        visit(child, mounts, seen, out);
    }
}
