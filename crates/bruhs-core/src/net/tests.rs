use super::public_ip;

#[test]
fn documentation_ranges_are_not_public() {
    for ip in ["2001:db8::1", "3fff::1", "3fff:fff:ffff::1", "192.0.2.1"] {
        assert!(!public_ip(ip.parse().unwrap()), "{ip}");
    }
    for ip in [
        "3fff:1000::1",
        "3ffe::1",
        "2606:4700:4700::1111",
        "140.82.112.6",
        "192.0.78.24",
        "192.88.1.1",
    ] {
        assert!(public_ip(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["192.0.0.1", "192.88.99.1"] {
        assert!(!public_ip(ip.parse().unwrap()), "{ip}");
    }
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config {
        cases: 256,
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    })]

    #[test]
    fn prop_public_ip_matches_ipv4_mapped_and_blocks_reserved(
        a in proptest::prelude::any::<u8>(),
        b in proptest::prelude::any::<u8>(),
        c in proptest::prelude::any::<u8>(),
        d in proptest::prelude::any::<u8>(),
    ) {
        let v4 = std::net::Ipv4Addr::new(a, b, c, d);
        let mapped = v4.to_ipv6_mapped();
        proptest::prop_assert_eq!(
            public_ip(std::net::IpAddr::V4(v4)),
            public_ip(std::net::IpAddr::V6(mapped)),
        );
        if v4.is_private()
            || v4.is_loopback()
            || v4.is_link_local()
            || v4.is_unspecified()
            || v4.is_multicast()
            || v4.is_broadcast()
            || v4.is_documentation()
            || a == 0
            || a >= 224
            || (a == 100 && (64..=127).contains(&b))
            || (a == 198 && (b == 18 || b == 19))
            || (a == 192 && ((b == 0 && c == 0) || (b == 88 && c == 99)))
        {
            proptest::prop_assert!(!public_ip(std::net::IpAddr::V4(v4)));
        }
    }
}
