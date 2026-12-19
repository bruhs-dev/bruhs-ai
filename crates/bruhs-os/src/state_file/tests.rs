use super::*;

#[test]
fn releasing_writer_does_not_leave_its_lock_on_an_inherited_descriptor() {
    let fixture = crate::temp::tempdir().unwrap();
    let path = fixture.path().join("state.json");
    let held = acquire_lock(&path).unwrap();
    let inherited = held.file.try_clone().unwrap();
    drop(held);
    let next = acquire_lock(&path).expect("completed writer must release its lock explicitly");
    drop(next);
    drop(inherited);
}
