use super::*;
use crate::temp::tempdir;
use std::fs;

fn supply(root: &Path, name: &str, kind: &str, online: Option<&str>) {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("type"), format!("{kind}\n")).unwrap();
    if let Some(online) = online {
        fs::write(dir.join("online"), format!("{online}\n")).unwrap();
    }
}

#[test]
fn linux_mains_online_is_ac() {
    let root = tempdir().unwrap();
    supply(root.path(), "BAT0", "Battery", None);
    supply(root.path(), "AC", "Mains", Some("1"));
    assert_eq!(linux_on_battery(root.path()), Some(false));
}

#[test]
fn linux_battery_without_mains_is_battery() {
    let root = tempdir().unwrap();
    supply(root.path(), "BAT0", "Battery", None);
    supply(root.path(), "AC", "Mains", Some("0"));
    assert_eq!(linux_on_battery(root.path()), Some(true));
}

#[test]
fn linux_usb_charger_online_is_ac() {
    for kind in ["USB", "USB_C", "USB_PD"] {
        let root = tempdir().unwrap();
        supply(root.path(), "BAT0", "Battery", None);
        supply(root.path(), "ucsi-source-psy-USBC000:001", kind, Some("1"));
        assert_eq!(linux_on_battery(root.path()), Some(false), "{kind}");
    }
}

#[test]
fn linux_unknown_supply_type_counts_only_when_online() {
    let root = tempdir().unwrap();
    supply(root.path(), "BAT0", "Battery", None);
    supply(root.path(), "dock", "Wireless", Some("0"));
    assert_eq!(linux_on_battery(root.path()), Some(true));
    supply(root.path(), "dock", "Wireless", Some("1"));
    assert_eq!(linux_on_battery(root.path()), Some(false));
}

#[test]
fn linux_offline_mains_without_battery_is_unknown() {
    let root = tempdir().unwrap();
    supply(root.path(), "AC", "Mains", Some("0"));
    assert_eq!(linux_on_battery(root.path()), None);
}

#[test]
fn linux_no_supplies_is_unknown() {
    let root = tempdir().unwrap();
    assert_eq!(linux_on_battery(root.path()), None);
    assert_eq!(linux_on_battery(&root.path().join("missing")), None);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a Mac power source"]
fn macos_reports_a_power_source() {
    assert!(on_battery().is_some());
}
