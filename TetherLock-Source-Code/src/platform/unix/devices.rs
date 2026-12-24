//! USB drives, read from sysfs (Linux) or ioreg (macOS). No root required.
use anyhow::{Context, Result};
use tetherlock_core::model::UsbDevice;
pub use tetherlock_core::monitor::Node;
use tetherlock_core::usbscan;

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

#[cfg(all(target_os = "linux", not(feature = "simulate")))]
pub fn list() -> Result<Vec<UsbDevice>> {
    let mounts = std::fs::read_to_string("/proc/mounts").context("Cannot read /proc/mounts")?;
    usbscan::linux_scan("/sys".as_ref(), &usbscan::linux_mounts(&mounts)).context("Cannot read /sys/block")
}

#[cfg(all(target_os = "linux", not(feature = "simulate")))]
pub fn node_state(instance_id: &str) -> Node {
    match usbscan::linux_present(instance_id) {
        Ok(true) => Node::Present,
        Ok(false) => Node::Gone,
        Err(_) => Node::Error,
    }
}

#[cfg(all(target_os = "macos", not(feature = "simulate")))]
fn run(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let out = std::process::Command::new(program).args(args).output().with_context(|| format!("Cannot run {program}"))?;
    anyhow::ensure!(out.status.success(), "{program} ended with {}", out.status);
    Ok(out.stdout)
}

/// The monitor asks several times per cycle: one `ioreg` answers them all.
#[cfg(all(target_os = "macos", not(feature = "simulate")))]
fn ioreg() -> Result<std::rc::Rc<Vec<u8>>> {
    use std::{cell::RefCell, rc::Rc, time::Instant};
    thread_local!(static LAST: RefCell<Option<(Instant, Rc<Vec<u8>>)>> = const { RefCell::new(None) });
    LAST.with(|last| {
        if let Some((at, tree)) = last.borrow().as_ref() {
            if at.elapsed() < std::time::Duration::from_millis(300) {
                return Ok(tree.clone());
            }
        }
        let tree = Rc::new(run("/usr/sbin/ioreg", &["-a", "-r", "-c", "IOUSBHostDevice", "-l"])?);
        *last.borrow_mut() = Some((Instant::now(), tree.clone()));
        Ok(tree)
    })
}

#[cfg(all(target_os = "macos", not(feature = "simulate")))]
pub fn list() -> Result<Vec<UsbDevice>> {
    let mounts = run("/sbin/mount", &[])?;
    usbscan::mac_scan(&ioreg()?, &usbscan::mac_mounts(&String::from_utf8_lossy(&mounts))).context("Unexpected ioreg output")
}

/// An ejected drive keeps its USB device: that is not a removal.
#[cfg(all(target_os = "macos", not(feature = "simulate")))]
pub fn node_state(instance_id: &str) -> Node {
    let Ok(tree) = ioreg() else { return Node::Error };
    match (usbscan::mac_present(&tree, instance_id), usbscan::mac_scan(&tree, &[])) {
        (Ok(false), _) => Node::Gone,
        (Ok(true), Ok(disks)) if disks.iter().any(|d| d.instance_id == instance_id) => Node::Present,
        (Ok(true), Ok(_)) => Node::Ejected,
        _ => Node::Error,
    }
}

pub fn dump() -> Result<()> {
    let dir = super::data_dir()?;
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("devices.json"), serde_json::to_string_pretty(&list()?)?)?;
    Ok(())
}
