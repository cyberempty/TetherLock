//! USB detection against a fake /sys tree and sample macOS output.
use tetherlock_core::usbscan::*;

#[cfg(unix)]
#[test]
fn linux_finds_usb_disks_and_notices_removal() {
    use std::fs;
    let root = tempfile::tempdir().unwrap();
    let sys = root.path().join("sys");
    let usb = sys.join("devices/usb1/1-2");
    let disk = usb.join("1-2:1.0/host0/block/sda");
    fs::create_dir_all(disk.join("sda1")).unwrap();
    for (file, value) in [("idVendor", "0781"), ("idProduct", "5581"), ("serial", "4C5300"), ("manufacturer", "SanDisk"), ("product", "Ultra")] {
        fs::write(usb.join(file), format!("{value}\n")).unwrap();
    }
    fs::write(disk.join("size"), "1000\n").unwrap();
    fs::write(disk.join("removable"), "1\n").unwrap();
    // An internal disk must be ignored.
    let internal = sys.join("devices/pci0/ata1/block/sdb");
    fs::create_dir_all(&internal).unwrap();
    fs::create_dir_all(sys.join("block")).unwrap();
    std::os::unix::fs::symlink(&disk, sys.join("block/sda")).unwrap();
    std::os::unix::fs::symlink(&internal, sys.join("block/sdb")).unwrap();

    let mounts = linux_mounts("/dev/sda1 /media/me/MY\\040KEY vfat rw 0 0\n/dev/sdb1 / ext4 rw 0 0\n");
    let found = linux_scan(&sys, &mounts).unwrap();
    assert_eq!(found.len(), 1);
    let d = &found[0];
    assert_eq!((d.vid, d.pid, d.serial.as_str(), d.capacity, d.removable), (0x0781, 0x5581, "4C5300", 512_000, true));
    assert_eq!((d.volumes[0].root.as_str(), d.volumes[0].label.as_str()), ("/media/me/MY KEY", "MY KEY"));

    assert!(linux_present(&d.instance_id).unwrap());
    // Another drive in the same port is not the same device.
    fs::write(usb.join("serial"), "OTHER").unwrap();
    assert!(!linux_present(&d.instance_id).unwrap());
    fs::remove_dir_all(&usb).unwrap();
    assert!(!linux_present(&d.instance_id).unwrap());
}

#[test]
fn mac_reads_ioreg_and_mount_output() {
    let ioreg = br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><array><dict>
<key>idVendor</key><integer>1921</integer><key>idProduct</key><integer>21889</integer><key>locationID</key><integer>1048576</integer>
<key>USB Serial Number</key><string>4C5300</string><key>USB Vendor Name</key><string>SanDisk</string><key>USB Product Name</key><string>Ultra</string>
<key>IORegistryEntryChildren</key><array><dict><key>IORegistryEntryChildren</key><array><dict>
  <key>BSD Name</key><string>disk4</string><key>Whole</key><true/><key>Size</key><integer>32000000000</integer>
  <key>IORegistryEntryChildren</key><array><dict><key>BSD Name</key><string>disk4s1</string><key>Whole</key><false/></dict></array>
</dict></array></dict></array></dict></array></plist>"#;
    let mounts = mac_mounts("/dev/disk4s1 on /Volumes/MY KEY (msdos, local, nodev)\n/dev/disk1s1 on / (apfs, local)\n");
    let found = mac_scan(ioreg, &mounts).unwrap();
    assert_eq!(found.len(), 1);
    let d = &found[0];
    assert_eq!((d.vid, d.pid, d.serial.as_str(), d.capacity), (0x0781, 0x5581, "4C5300", 32_000_000_000));
    assert_eq!((d.volumes[0].root.as_str(), d.volumes[0].filesystem.as_str()), ("/Volumes/MY KEY", "msdos"));
    assert!(mac_scan(b"\n", &mounts).unwrap().is_empty());
    // Ejected: the disk is gone but the device is still plugged in.
    let ejected = String::from_utf8_lossy(ioreg).replace("BSD Name", "Other");
    assert!(mac_scan(ejected.as_bytes(), &mounts).unwrap().is_empty());
    assert!(mac_present(ejected.as_bytes(), &d.instance_id).unwrap());
    assert!(!mac_present(b"\n", &d.instance_id).unwrap());
}
