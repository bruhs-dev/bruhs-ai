use super::*;

#[test]
fn posix_rules_cover_both_hemispheres_and_all_year_daylight_time() {
    let la = Footer::parse("PST8PDT,M3.2.0,M11.1.0", true).unwrap();
    // 2026-03-08 09:59:59Z is 01:59:59 PST; a second later it is 03:00 PDT.
    assert_eq!(la.type_at(1_772_963_999).offset, -8 * 3600);
    assert_eq!(&*la.type_at(1_772_964_000).abbreviation, "PDT");
    let sydney = Footer::parse("AEST-10AEDT,M10.1.0,M4.1.0/3", true).unwrap();
    // January is summer in Sydney.
    assert_eq!(&*sydney.type_at(1_767_225_600).abbreviation, "AEDT");
    assert_eq!(&*sydney.type_at(1_782_864_000).abbreviation, "AEST");
    let always = Footer::parse("EST5EDT,0/0,J365/25", true).unwrap();
    for utc in [0, 15_000_000, 31_535_999, 1_800_000_000] {
        assert_eq!(&*always.type_at(utc).abbreviation, "EDT", "{utc}");
    }
    let quoted = Footer::parse("<+0545>-5:45", true).unwrap();
    assert_eq!(quoted.std.offset, 5 * 3600 + 45 * 60);
    assert_eq!(&*quoted.std.abbreviation, "+0545");
    assert!(Footer::parse("EST5EDT", false).is_none());
    assert!(Footer::parse("PST8PDT,M3.2.0,M11.1.0/-1", false).is_none());
}
