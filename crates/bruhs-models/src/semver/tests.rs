use super::*;

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

#[test]
fn parses_and_displays_round_trip() {
    for text in [
        "0.0.0",
        "1.2.3",
        "18446744073709551615.0.1",
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-0.3.7",
        "1.0.0-x.7.z.92",
        "1.0.0-x-y-z.--",
        "1.0.0+20130313144700",
        "1.0.0-beta+exp.sha.5114f85",
        "1.0.0+21AF26D3----117B344092BD",
        "1.0.0+001",
        "2.0.0-nightly.20261204",
    ] {
        assert_eq!(v(text).to_string(), text);
    }
    let parsed = v("1.2.3-rc.1+build.5");
    assert_eq!((parsed.major, parsed.minor, parsed.patch), (1, 2, 3));
    assert_eq!(parsed.pre.as_str(), "rc.1");
    assert_eq!(parsed.build.as_str(), "build.5");
}

#[test]
fn rejects_what_semver_rejects() {
    for text in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "v1.2.3",
        " 1.2.3",
        "1.2.3 ",
        "01.2.3",
        "1.02.3",
        "1.2.03",
        "1.2.3-",
        "1.2.3+",
        "1.2.3-+b",
        "1.2.3-a..b",
        "1.2.3-.a",
        "1.2.3-a.",
        "1.2.3-01",
        "1.2.3-a.00",
        "1.2.3+a..b",
        "1.2.3-a_b",
        "1.2.3-é",
        "18446744073709551616.0.0",
        "1.2.3x",
        "1.2.3+b-c+d",
    ] {
        assert_eq!(Version::parse(text), Err(Error), "{text:?}");
    }
    assert!(Version::parse("1.2.3-0a").is_ok());
    assert!(Version::parse("1.2.3-0").is_ok());
}

#[test]
fn precedence_follows_the_spec_example() {
    let order = [
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-alpha.beta",
        "1.0.0-beta",
        "1.0.0-beta.2",
        "1.0.0-beta.11",
        "1.0.0-rc.1",
        "1.0.0",
        "1.0.1",
        "1.1.0",
        "2.0.0",
    ];
    for (i, a) in order.iter().enumerate() {
        for (j, b) in order.iter().enumerate() {
            assert_eq!(v(a).cmp_precedence(&v(b)), i.cmp(&j), "{a} vs {b}");
        }
    }
    assert_eq!(v("1.0.0+a").cmp_precedence(&v("1.0.0+b")), Ordering::Equal);
    assert_eq!(
        v("1.0.0-99999999999999999999").cmp_precedence(&v("1.0.0-100")),
        Ordering::Greater
    );
}
