use super::*;

#[test]
fn a_relaunch_opens_a_new_instance_of_the_bundle_or_runs_the_build() {
    let bundled = relaunch_command(Some(Path::new("/Applications/Bruhs.app")), None);
    assert_eq!(bundled.get_program(), "/usr/bin/open");
    let args: Vec<_> = bundled.get_args().collect();
    assert_eq!(args, ["-n", "/Applications/Bruhs.app"]);
    let source = relaunch_command(None, Some(Path::new("/src/target/debug/bruhs-desktop")));
    assert_eq!(source.get_program(), "/src/target/debug/bruhs-desktop");
    assert_eq!(source.get_args().count(), 0);
}
