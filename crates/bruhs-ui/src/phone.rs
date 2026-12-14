//! Use the same permission names on both sides of a pairing.
use bruhs_models::mobile::{MobileScope, MobileScopes};

pub const OPTIONAL_SCOPES: [MobileScope; 7] = [
    MobileScope::Prompt,
    MobileScope::Approve,
    MobileScope::Diff,
    MobileScope::LinkedDrafts,
    MobileScope::Usage,
    MobileScope::Terminal,
    MobileScope::TerminalInput,
];

pub fn permission(scope: MobileScope) -> &'static str {
    match scope {
        MobileScope::Read => "Read threads",
        MobileScope::TerminalInput => "Control the active terminal and run shell commands",
        MobileScope::Terminal => "Read the active terminal across all projects",
        MobileScope::Usage => "View cost, tokens and limits",
        MobileScope::Prompt => "Send prompts and replies",
        MobileScope::Approve => "Approve or deny tool requests",
        MobileScope::Diff => "View changes and linked files",
        MobileScope::LinkedDrafts => "Create threads and open linked drafts",
    }
}

pub fn access_summary(scopes: &MobileScopes) -> String {
    if scopes.len() == 1 && scopes.contains(&MobileScope::Read) {
        return "Read only".into();
    }
    scopes
        .iter()
        .map(|scope| match scope {
            MobileScope::Read => "Read",
            MobileScope::TerminalInput => "Run shell commands",
            MobileScope::Terminal => "Active terminal",
            MobileScope::Usage => "Cost, tokens and limits",
            MobileScope::Prompt => "Reply",
            MobileScope::Approve => "Tool approvals",
            MobileScope::Diff => "Changes and files",
            MobileScope::LinkedDrafts => "New threads and drafts",
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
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
}
