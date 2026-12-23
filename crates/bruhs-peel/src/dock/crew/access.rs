use super::*;
use bruhs_models::agent::AgentProvider;

#[derive(Clone, Copy)]
pub(crate) enum Choice {
    Level(AccessLevel),
    Send,
    Deliver,
    Computer,
}

fn state(value: bool) -> &'static str {
    if value {
        "On"
    } else {
        "Off"
    }
}

pub(super) fn describe(access: &BruhAccess, computer: bool, provider: AgentProvider) -> String {
    let level = effective_level(access.level, provider);
    let browser = if computer && !computer_on(computer, access, provider) {
        "On, inactive"
    } else {
        state(computer)
    };
    format!(
        "{}\nSend as me · {}     Deliver code · {}     Computer · {browser}",
        access_summary(level),
        state(access.send_as_me),
        state(access.can_deliver)
    )
}

fn details(agent: &ReactiveAgent, b: &BruhState) -> String {
    let project = if agent.project_path.is_empty() {
        "No project"
    } else {
        &agent.project_path
    };
    format!("{}   ·   {}\nID   ·   {}\n{project}\n\nGranted accounts and logins\n{} plugins   ·   {} mailboxes   ·   {} vault entries",
        agent.name, agent.model, agent.id, b.apps.len(), b.mail.len(), b.vault.len())
}

pub(super) const BROWSER: &str = "Computer uses a separate browser that keeps its logins. At Full access, this bruh can act on signed-in sites without asking. Turning it off closes the browser and keeps its profile.";
pub(super) const DELIVERY: &str =
    "Deliver code lets this bruh push changes, open pull requests and merge code at Full access.";

impl Crew {
    pub(super) fn permission_text(&self, agent: &ReactiveAgent) -> String {
        let Some(b) = self.bruh() else {
            return String::new();
        };
        let provider = AgentProvider::for_model(&agent.model);
        let mut text = format!(
            "{}\n\n{}\n\n{SEND_AS_ME_HINT}\n\n{DELIVERY}\n\n{BROWSER}",
            describe(&b.access, b.computer, provider),
            details(agent, b)
        );
        if let Some(reason) = level_unavailable(AccessLevel::Ask, provider) {
            text.push_str(&format!("\n\n{reason}"));
        }
        if let Some(reason) = computer_switch_reason(
            b.access.level,
            provider,
            Some(self.snapshot.protocol),
            false,
        ) {
            text.push_str(&format!("\n\n{reason}"));
        }
        text
    }

    fn offered(&self, choice: Choice) -> bool {
        let (Some(agent), Some(b)) = (self.agent(), self.bruh()) else {
            return false;
        };
        let provider = AgentProvider::for_model(&agent.model);
        let level = b.access.level;
        match choice {
            Choice::Level(chosen) => {
                chosen != level && level_unavailable(chosen, provider).is_none()
            }
            Choice::Send => true,
            Choice::Deliver => level == AccessLevel::Full,
            Choice::Computer => !computer_switch_off(level, provider, Some(self.snapshot.protocol)),
        }
    }

    pub(super) fn permission_controls(&self, parts: &mut Vec<View<Action>>, enabled: bool) {
        let Some(b) = self.bruh() else { return };
        let control = |key, title: String, choice| {
            button(key, title, edit(Edit::Review(Intent::Permission(choice))))
                .enabled(enabled && self.offered(choice))
        };
        let level =
            |key, value: AccessLevel| control(key, value.label().into(), Choice::Level(value));
        parts.push(
            row([
                level("crew-read-only", AccessLevel::ReadOnly),
                level("crew-ask", AccessLevel::Ask),
                level("crew-full", AccessLevel::Full),
            ])
            .gap(6)
            .height(34),
        );
        parts.push(
            row([
                control(
                    "crew-send-as-me",
                    format!("Send as me · {}", state(b.access.send_as_me)),
                    Choice::Send,
                ),
                control(
                    "crew-deliver",
                    format!("Deliver · {}", state(b.access.can_deliver)),
                    Choice::Deliver,
                ),
                control(
                    "crew-computer",
                    format!("Computer · {}", state(b.computer)),
                    Choice::Computer,
                ),
            ])
            .gap(6)
            .height(34),
        );
    }

    pub(super) fn permission_review(&self, choice: Choice) -> Result<Review, &'static str> {
        let unavailable = "That permission is unavailable.";
        if self.tab != Tab::Access || !self.offered(choice) {
            return Err(unavailable);
        }
        let agent = self.agent().ok_or(unavailable)?;
        let b = self.bruh().ok_or(unavailable)?;
        let mut next = current_settings(&self.snapshot, &agent.id).ok_or(unavailable)?;
        match choice {
            Choice::Level(chosen) => {
                next.access.level = chosen;
                if chosen != AccessLevel::Full {
                    next.access.can_deliver = false;
                }
            }
            Choice::Send => next.access.send_as_me = !next.access.send_as_me,
            Choice::Deliver => next.access.can_deliver = !next.access.can_deliver,
            Choice::Computer => next.computer = !next.computer,
        }
        let provider = AgentProvider::for_model(&agent.model);
        let [command]: [ReactiveCommand; 1] =
            settings_commands_for(Some(self.snapshot.protocol), agent, b, &next)
                .try_into()
                .map_err(|_| unavailable)?;
        let before = describe(&b.access, b.computer, provider);
        let after = describe(&next.access, next.computer, provider);
        let title = match choice {
            Choice::Computer if next.computer => "Turn on Computer",
            Choice::Computer => "Turn off Computer",
            _ => "Change access",
        };
        let mut body = format!(
            "{}\n\nCurrent\n{before}\n\nAfter this change\n{after}",
            details(agent, b)
        );
        if next.access.send_as_me {
            body.push_str(&format!("\n\n{SEND_AS_ME_HINT}"));
        }
        if next.access.can_deliver {
            body.push_str(&format!("\n\n{DELIVERY}"));
        }
        if b.computer || next.computer {
            body.push_str(&format!("\n\n{BROWSER}"));
        }
        Ok(Review::new(title, body, command))
    }
}
