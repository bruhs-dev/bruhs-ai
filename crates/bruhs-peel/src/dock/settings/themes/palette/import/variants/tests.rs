use super::*;
fn input(name: &str, mode: Mode) -> (PathBuf, Theme) {
    let mut file = Theme::new(
        name,
        BTreeMap::from([(
            mode,
            [(Role::Canvas, "#123".to_string())].into_iter().collect(),
        )]),
    );
    file.validate().expect("valid variant");
    (PathBuf::from(format!("{name}.json")), file)
}
#[test]
fn theme_variants_match_only_a_single_unambiguous_light_and_dark_pair() {
    let first = input("Daylight", Mode::Light);
    let second = input("Daydark", Mode::Dark);
    assert_eq!(group(vec![first, second]).len(), 2);
    let mut dark = input("Tide DARK", Mode::Dark);
    let mut light = input("Tide light", Mode::Light);
    assert_eq!(
        group(vec![
            dark.clone(),
            light.clone(),
            input("Dark Tide", Mode::Dark)
        ])
        .len(),
        3
    );
    assert_eq!(
        group(vec![dark.clone(), light.clone(), input("Tide", Mode::Dark)]).len(),
        3
    );
    assert_eq!(
        group(vec![dark.clone(), input("Tide Light", Mode::Dark)]).len(),
        2
    );
    dark.1.css = ":root { --bruhs-canvas: #272; }".into();
    assert_eq!(group(vec![dark.clone(), light.clone()]).len(), 2);
    light.1.css.clone_from(&dark.1.css);
    let paired = group(vec![dark.clone(), light]);
    assert_eq!(paired.len(), 1);
    assert_eq!(paired[0].name, "Tide");
    assert_eq!(paired[0].css, dark.1.css);
    assert_eq!(paired[0].modes.len(), 2);
}
#[test]
fn theme_variant_collisions_use_file_names_then_unique_suffixes() {
    let mut files = vec![input("Tide", Mode::Dark), input("Tide", Mode::Light)];
    files[0].0 = "tide-dark.json".into();
    files[1].0 = "tide-light.json".into();
    let grouped = group(files);
    assert_eq!(grouped.len(), 1);
    assert_eq!(grouped[0].name, "Tide");
    let many = group(vec![input("Tide", Mode::Light); 3]);
    assert_eq!(many.iter().map(|f| &f.id).collect::<BTreeSet<_>>().len(), 3);
}
