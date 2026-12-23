//! A stable, private id for this computer: SHA-256 of the product name and
//! the machine's own id (IOPlatformUUID on macOS, MachineGuid on Windows,
//! /etc/machine-id on Linux). It stays the same after a reinstall, so the
//! free trial does too, and means nothing outside this product.

use sha2::{Digest, Sha256};

pub fn device_hash(product: &str, machine_id: &str) -> String {
    hex::encode(Sha256::digest(format!("{product}:{}", machine_id.trim()).as_bytes()))
}

/// The machine's own id, or `None` if it can't be read.
pub fn machine_id() -> Option<String> {
    let id = read_machine_id()?;
    let id = id.trim().to_string();
    (!id.is_empty()).then_some(id)
}

#[cfg(target_os = "macos")]
fn read_machine_id() -> Option<String> {
    let out = std::process::Command::new("/usr/sbin/ioreg").args(["-rd1", "-c", "IOPlatformExpertDevice"]).output().ok()?;
    parse_ioreg(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(target_os = "windows")]
fn read_machine_id() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("reg")
        .args(["query", r"HKLM\SOFTWARE\Microsoft\Cryptography", "/v", "MachineGuid", "/reg:64"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    parse_reg_query(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn read_machine_id() -> Option<String> {
    std::fs::read_to_string("/etc/machine-id").or_else(|_| std::fs::read_to_string("/var/lib/dbus/machine-id")).ok()
}

/// `"IOPlatformUUID" = "1234-..."` from `ioreg` output.
#[allow(dead_code)]
fn parse_ioreg(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.contains("\"IOPlatformUUID\""))?;
    line.split('"').nth(3).map(str::to_string)
}

/// `MachineGuid    REG_SZ    1234-...` from `reg query` output.
#[allow(dead_code)]
fn parse_reg_query(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.trim_start().starts_with("MachineGuid"))?;
    line.split_whitespace().nth(2).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_stable_hex_and_product_specific() {
        let a = device_hash("grandies-chess", "ABC-123");
        assert_eq!(a.len(), 64);
        assert_eq!(a, device_hash("grandies-chess", " ABC-123\n"));
        assert_ne!(a, device_hash("other", "ABC-123"));
    }

    #[test]
    fn parses_ioreg_and_reg_output() {
        let ioreg = "  | {\n    \"IOPlatformSerialNumber\" = \"C02\"\n    \"IOPlatformUUID\" = \"1C2D3E4F-AAAA-BBBB-CCCC-112233445566\"\n";
        assert_eq!(parse_ioreg(ioreg).as_deref(), Some("1C2D3E4F-AAAA-BBBB-CCCC-112233445566"));
        let reg = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Cryptography\r\n    MachineGuid    REG_SZ    0b1c2d3e-0000-1111-2222-333344445555\r\n";
        assert_eq!(parse_reg_query(reg).as_deref(), Some("0b1c2d3e-0000-1111-2222-333344445555"));
        assert_eq!(parse_ioreg("nothing"), None);
    }

    #[test]
    fn reads_this_machines_id() {
        assert!(machine_id().is_some(), "every supported platform has a machine id");
    }
}
