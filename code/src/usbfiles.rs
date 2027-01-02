//! Registration folder on the key. Never formats or touches other files.
use crate::model::Registration;
use anyhow::{bail, Context, Result};
use rand::Rng;
use serde_json::json;
use std::path::{Path, PathBuf};

pub const DEFAULT_FOLDER: &str = "TetherLock";
const FILES: [&str; 4] = ["device.json", "registration.json", "configuration.json", "version.txt"];

pub fn random_hex(bytes: usize) -> String {
    let mut rng = rand::rngs::OsRng;
    (0..bytes).map(|_| format!("{:02x}", rng.gen::<u8>())).collect()
}

pub fn validate_folder_name(name: &str) -> Result<()> {
    let n = name.trim();
    if n.is_empty() || n.len() > 64 || n != name {
        bail!("The name must be 1 to 64 characters, with no leading or trailing spaces");
    }
    if n.ends_with('.') || n.chars().any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c)) {
        bail!("The name contains characters Windows does not allow");
    }
    let stem = n.split('.').next().unwrap_or("").to_ascii_uppercase();
    let numbered = stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit());
    if ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || numbered {
        bail!("Name reserved by Windows");
    }
    Ok(())
}

/// Looks for the top-level folder holding the given token, so recognition
/// survives renaming the folder.
pub fn find_folder(root: &Path, token: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let file = entry.path().join("device.json");
        let small = std::fs::metadata(&file).map(|m| m.is_file() && m.len() < 65_536).unwrap_or(false);
        if !small {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        if v.get("token").and_then(|t| t.as_str()) == Some(token) {
            return Some(entry.path());
        }
    }
    None
}

pub fn create(root: &Path, name: &str, reg: &Registration) -> Result<PathBuf> {
    validate_folder_name(name)?;
    let dir = root.join(name);
    if dir.exists() {
        // Only reuse our own folder or an empty one.
        let ours = dir.join("version.txt").is_file() && dir.join("device.json").is_file();
        let empty = dir.is_dir() && std::fs::read_dir(&dir)?.next().is_none();
        if !(ours || empty) {
            bail!("The key already has an item named '{name}' with other contents: choose another name");
        }
    }
    std::fs::create_dir_all(&dir).context("Could not create the folder on the key")?;
    let d = &reg.device;
    let write = |file: &str, content: String| std::fs::write(dir.join(file), content).with_context(|| format!("Failed to write {file}"));
    write("device.json", serde_json::to_string_pretty(&json!({
        "token": reg.token, "vendor": d.vendor, "product": d.product, "serial": d.serial,
        "vid": format!("{:04X}", d.vid), "pid": format!("{:04X}", d.pid), "capacity": d.capacity,
    }))?)?;
    write("registration.json", serde_json::to_string_pretty(&json!({
        "registered_at": reg.registered_at,
        "identification": if d.strong_identity() { "hardware serial" } else { "weak (no serial)" },
    }))?)?;
    write("configuration.json", serde_json::to_string_pretty(&json!({ "format": 1 }))?)?;
    write("version.txt", "1\n".into())?;
    Ok(dir)
}

/// Removes only the four registration files.
pub fn remove(dir: &Path) -> Result<()> {
    for f in FILES {
        let p = dir.join(f);
        if p.is_file() {
            std::fs::remove_file(p)?;
        }
    }
    let _ = std::fs::remove_dir(dir); // succeeds only if empty
    Ok(())
}

/// Checks that the registration files exist and are consistent.
pub fn verify(root: &Path, reg: &Registration) -> Result<PathBuf> {
    let dir = find_folder(root, &reg.token).context("Registration folder not found or device.json altered")?;
    for f in FILES {
        if !dir.join(f).is_file() {
            bail!("Missing file: {f}");
        }
    }
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("device.json"))?)?;
    if v["serial"] != reg.device.serial.as_str() || v["capacity"] != reg.device.capacity {
        bail!("device.json does not match the registered device");
    }
    Ok(dir)
}
