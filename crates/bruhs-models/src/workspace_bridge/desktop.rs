//! Desktop-only requests. No wire variant can authorize, execute or undo.
use super::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "section", rename_all = "snake_case", deny_unknown_fields)]
pub enum DesktopRead {
    Access,
    Crew {
        #[serde(default)]
        offset: usize,
    },
    Settings,
    Integrations {
        #[serde(default)]
        offset: usize,
    },
    Mailboxes {
        #[serde(default)]
        offset: usize,
    },
    MailThreads {
        mailbox_id: String,
        #[serde(default)]
        query: String,
        #[serde(default)]
        page: u64,
    },
    MailMessages {
        mailbox_id: String,
        thread_id: String,
        #[serde(default)]
        offset: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum DesktopAction {
    UpdateRecord {
        target_id: String,
        replacement: WorkflowOperation,
    },
    DeleteRecord {
        domain: AgentDomain,
        target_id: String,
    },
    Complete {
        domain: AgentDomain,
        target_id: String,
        completed: bool,
    },
    StartChat {
        title: String,
        prompt: String,
    },
    SetCrewRunning {
        agent_id: String,
        running: bool,
    },
    SetNotifications {
        in_app: bool,
    },
    TestIntegration {
        account_id: String,
    },
    OpenConnections {
        mail: bool,
    },
    DraftMail {
        mailbox_id: String,
        to: String,
        subject: String,
        body: String,
    },
}

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= MAX_ID_BYTES && !id.chars().any(char::is_control)
}

impl DesktopAction {
    pub fn validate(&self) -> Result<(), &'static str> {
        use DesktopAction::*;
        let valid = match self {
            UpdateRecord {
                target_id,
                replacement,
            } => valid_id(target_id) && replacement.is_valid(),
            DeleteRecord { domain, target_id } => {
                *domain != AgentDomain::Chat && valid_id(target_id)
            }
            Complete {
                domain, target_id, ..
            } => {
                matches!(
                    domain,
                    AgentDomain::Tasks | AgentDomain::People | AgentDomain::Chat
                ) && valid_id(target_id)
            }
            StartChat { title, prompt } => {
                !title.trim().is_empty()
                    && title.len() <= 4096
                    && !prompt.trim().is_empty()
                    && !prompt.trim_start().starts_with('/')
            }
            SetCrewRunning { agent_id, .. } => valid_id(agent_id),
            TestIntegration { account_id } => valid_id(account_id),
            DraftMail {
                mailbox_id,
                to,
                subject,
                body,
            } => {
                valid_id(mailbox_id)
                    && !to.trim().is_empty()
                    && !body.trim().is_empty()
                    && !to.chars().chain(subject.chars()).any(char::is_control)
            }
            SetNotifications { .. } | OpenConnections { .. } => true,
        };
        valid.then_some(()).ok_or("Invalid action, target or content. Chat deletion is unavailable. Use complete to settle a thread.")
    }
}

impl DesktopRead {
    pub fn validate(&self) -> Result<(), &'static str> {
        use DesktopRead::*;
        let valid = match self {
            Access | Settings => true,
            MailThreads {
                mailbox_id,
                query,
                page,
            } => {
                valid_id(mailbox_id) && query.len() <= MAX_QUERY_BYTES && *page <= MAX_OFFSET as u64
            }
            MailMessages {
                mailbox_id,
                thread_id,
                offset,
            } => valid_id(mailbox_id) && valid_id(thread_id) && *offset <= MAX_OFFSET,
            Crew { offset } | Integrations { offset } | Mailboxes { offset } => {
                *offset <= MAX_OFFSET
            }
        };
        valid
            .then_some(())
            .ok_or("Invalid desktop read identifier, query or page.")
    }
}
