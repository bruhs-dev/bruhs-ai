use super::*;
#[test]
fn summaries_distinguish_reply_access_from_creating_threads() {
    let mut scopes = MobileScopes::from([MobileScope::Read]);
    assert_eq!(access_summary(&scopes), "Read only");
    scopes.insert(MobileScope::Prompt);
    assert_eq!(access_summary(&scopes), "Read, Reply");
    scopes.insert(MobileScope::LinkedDrafts);
    assert_eq!(
        access_summary(&scopes),
        "Read, Reply, New threads and drafts"
    );
}
