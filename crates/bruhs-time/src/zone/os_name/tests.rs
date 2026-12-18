use super::*;

#[test]
fn localtime_links() {
    assert_eq!(
        zone_from_link("/usr/share/zoneinfo/Europe/Berlin"),
        Some("Europe/Berlin")
    );
    assert_eq!(
        zone_from_link("../usr/share/zoneinfo/Etc/UTC"),
        Some("Etc/UTC")
    );
    assert_eq!(
        zone_from_link("/etc/zoneinfo/Asia/Tokyo"),
        Some("Asia/Tokyo")
    );
    assert_eq!(zone_from_link("../etc/zoneinfo/UTC"), Some("UTC"));
    assert_eq!(zone_from_link("/var/db/timezone/zoneinfo/UTC"), None);
}

#[test]
fn openwrt_config() {
    let config = "config system\n\toption hostname 'x'\n\toption timezone 'CST-8'\n\toption zonename 'Asia/Shanghai'\n";
    assert_eq!(openwrt(config.as_bytes()).as_deref(), Some("Asia/Shanghai"));
    let only_posix = "config system\n  option timezone \"CST-8\" # comment\n";
    assert_eq!(openwrt(only_posix.as_bytes()).as_deref(), Some("CST-8"));
    let other_section = "config other\n option zonename 'Europe/Paris'\n";
    assert_eq!(openwrt(other_section.as_bytes()), None);
    let extra_word = "config system\n option zonename 'A' 'B'\n";
    assert_eq!(openwrt(extra_word.as_bytes()), None);
    assert_eq!(openwrt(b"config system\n option zonename 'Asia\n"), None);
    // Words past the ones the parser needs are never read.
    let unread = b"config x 'broken\nconfig system\n option zonename Etc/UTC\n\xff";
    assert_eq!(openwrt(unread).as_deref(), Some("Etc/UTC"));
}

#[test]
fn words_split_like_the_config_parser() {
    let all = |line| Words(line).collect::<Vec<_>>();
    assert_eq!(
        all("  option timezone 'CST-8'\n"),
        [Ok("option"), Ok("timezone"), Ok("CST-8")]
    );
    assert_eq!(all(r#""time 'Zone'""#), [Ok("time 'Zone'")]);
    assert_eq!(all("# all comment"), []);
    assert_eq!(all("a 'open"), [Ok("a"), Err(())]);
}

#[cfg(any(target_vendor = "apple", target_os = "linux"))]
#[test]
fn the_os_names_a_known_zone() {
    if let Some(name) = local_zone_name() {
        assert!(crate::Zone::named(&name).is_some(), "{name}");
    }
}
