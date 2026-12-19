use super::{Announcements, Readout};
#[test]
fn readout_levels_announce_each_message_once_before_steps() {
    let mut r = Readout::default();
    r.status("Working");
    r.tool_start("Reviewing the changes.", "Read");
    assert_eq!(r.latest.as_ref(), "Working");
    r.mode = Announcements::Messages;
    r.tool_start("Reviewing the changes.", "Read");
    assert_eq!(r.latest.as_ref(), "Reviewing the changes.");
    r.mode = Announcements::Everything;
    r.tool_start("Reviewing the changes. Found the file.", "Edit");
    assert_eq!(r.latest.as_ref(), "Found the file. Running Edit.");
}
