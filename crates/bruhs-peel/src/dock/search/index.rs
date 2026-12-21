use super::{
    library::load::{meeting_records, records, workspace, Object},
    life, Sidebar,
};
use bruhs_models::{
    CaptureKind, CaptureRecord, InboxConversation, KnowledgeDocument, LifeContext, Meeting,
    MeetingStatus, PersonProfile, SearchDocument as Record, SearchIndex, SearchKind as Kind,
    SourceClip, TranscriptSegment,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

fn join(parts: impl IntoIterator<Item = String>) -> String {
    parts
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn local(app: &Sidebar) -> SearchIndex {
    let mut docs = Vec::new();
    for id in app.active_ids() {
        let thread = &app.threads[id];
        docs.push(Record::new(
            id,
            Kind::Thread,
            &thread.title,
            app.project_name(thread),
            join([
                thread.reply.branch().unwrap_or_default().to_owned(),
                thread
                    .project
                    .map(|p| app.projects[p].path.clone())
                    .unwrap_or_default(),
                thread.reply.search_text(),
            ]),
            thread.updated_at_ms,
        ));
    }
    let projects = app.dock.board.saved_projects();
    let names: HashMap<_, _> = projects.iter().map(|p| (&p.id, &p.name)).collect();
    let mut counts = HashMap::new();
    for task in app.dock.board.items.iter() {
        let item = task.planning_record();
        if let Some(id) = &task.project_id {
            *counts.entry(id).or_insert(0usize) += 1;
        }
        docs.push(Record::new(
            item.id,
            Kind::Task,
            item.title,
            task.project_id
                .as_ref()
                .and_then(|id| names.get(id).map(|s| s.as_str()))
                .unwrap_or("No project"),
            join([
                item.description.unwrap_or_default(),
                item.due_date.unwrap_or_default(),
                item.status.label().to_owned(),
                item.priority.label().to_owned(),
                item.planning.cycle.unwrap_or_default(),
                item.planning.waiting_on.unwrap_or_default(),
                item.planning
                    .recurrence
                    .map(|r| r.label().to_owned())
                    .unwrap_or_default(),
            ]),
            item.updated_at,
        ));
    }
    for p in projects.iter() {
        let count = counts.get(&p.id).copied().unwrap_or_default();
        docs.push(Record::new(
            &p.id,
            Kind::Project,
            &p.name,
            format!("{count} task{}", if count == 1 { "" } else { "s" }),
            "",
            0,
        ));
    }
    let agenda = &app.dock.agenda;
    for event in agenda.events.iter() {
        docs.push(Record::new(
            &event.id,
            Kind::Event,
            &event.title,
            if event.all_day {
                "All day event"
            } else {
                "Calendar event"
            },
            event.notes.as_deref().unwrap_or_default(),
            event.start_at_ms.unwrap_or_default(),
        ));
    }
    for link in &agenda.preferences.links {
        docs.push(Record::new(
            &link.id,
            Kind::SchedulingLink,
            &link.title,
            format!("{} minutes, #/book/{}", link.duration_minutes, link.slug),
            format!(
                "{} hour notice, {} day window",
                link.minimum_notice_hours, link.booking_window_days
            ),
            agenda.preferences.updated_at_ms,
        ));
    }
    let mut originals = HashMap::new();
    for event in agenda.google_events.iter() {
        originals
            .entry(&event.id)
            .and_modify(|row| *row = None)
            .or_insert(Some(event));
    }
    for event in agenda.visible_invitations() {
        let original = originals.get(&event.id).copied().flatten();
        let attendees = original
            .into_iter()
            .flat_map(|raw| &raw.attendees)
            .map(|attendee| {
                attendee
                    .display_name
                    .clone()
                    .unwrap_or_else(|| attendee.email.clone())
            });
        docs.push(Record::new(
            &event.id,
            Kind::Event,
            &event.title,
            "Google Calendar",
            join(event.notes.clone().into_iter().chain(attendees)),
            original.map_or(0, |raw| raw.updated_at),
        ));
    }
    docs.extend(agenda.notes.iter().map(Record::from));
    SearchIndex::new(docs)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct People {
    records: Vec<Object<PersonProfile>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct History {
    #[serde(deserialize_with = "meeting_records")]
    records: Vec<Meeting>,
    transcripts: BTreeMap<String, Vec<TranscriptSegment>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Saved {
    people_cache: Object<People>,
    meeting_cache: Object<History>,
    knowledge_documents: Vec<Object<KnowledgeDocument>>,
    source_clips: Vec<Object<SourceClip>>,
    inbox_conversations: Vec<Object<InboxConversation>>,
    captures: Vec<Object<CaptureRecord>>,
    life_context: Object<LifeContext>,
}

#[derive(Default)]
pub(crate) struct Catalog {
    pub(super) index: SearchIndex,
    pub(super) captured_notes: HashSet<String>,
}

pub(super) fn read(path: &Path) -> Result<Catalog, ()> {
    let saved: Saved = workspace(path)?;
    let mut docs = Vec::new();
    let mut captured_notes = HashSet::new();
    for person in records(saved.people_cache.0.records, |p| &p.id)? {
        let count = person.observations.len();
        docs.push(Record::new(
            person.id,
            Kind::Person,
            person.display_name,
            format!("{count} observation{}", if count == 1 { "" } else { "s" }),
            join(
                person
                    .aliases
                    .into_iter()
                    .chain(person.observations.into_iter().map(|o| o.text)),
            ),
            person.updated_at,
        ));
    }
    for capture in records(saved.captures, |c| &c.id)? {
        if capture.target_id.is_some() {
            continue;
        }
        let (kind, label) = match capture.kind {
            CaptureKind::Note => {
                captured_notes.insert(capture.id.clone());
                (Kind::Document, "Captured note")
            }
            CaptureKind::MessageDraft => (Kind::Conversation, "Message draft"),
            _ => continue,
        };
        docs.push(Record::new(
            capture.id,
            kind,
            capture.title,
            label,
            capture.body,
            capture.updated_at_ms,
        ));
    }
    for item in records(saved.inbox_conversations, |c| &c.id)? {
        let names = item
            .participants
            .into_iter()
            .map(|p| p.display_name)
            .collect::<Vec<_>>()
            .join(", ");
        docs.push(Record::new(
            item.id,
            Kind::Conversation,
            item.subject,
            format!("{} · {names}", item.source.label()),
            join(item.messages.into_iter().map(|m| m.body)),
            item.updated_at_ms,
        ));
    }
    for doc in records(saved.knowledge_documents, |d| &d.id)? {
        if captured_notes.contains(&doc.id) {
            return Err(());
        }
        docs.push(Record::new(
            doc.id,
            Kind::Document,
            doc.title,
            doc.tags
                .iter()
                .map(|tag| format!("#{tag}"))
                .collect::<Vec<_>>()
                .join(" "),
            join(std::iter::once(doc.body_markdown).chain(doc.links.into_iter().map(|l| l.label))),
            doc.updated_at_ms,
        ));
    }
    for clip in records(saved.source_clips, |c| &c.id)? {
        docs.push(Record::new(
            clip.id,
            Kind::Clip,
            clip.title,
            clip.source_url,
            join([
                clip.excerpt,
                clip.source_name,
                clip.author,
                clip.tags.join(" "),
            ]),
            clip.updated_at_ms,
        ));
    }
    meetings(&mut docs, saved.meeting_cache.0)?;
    life::validate_records(&saved.life_context.0).map_err(|_| ())?;
    life_records(&mut docs, saved.life_context.0);
    Ok(Catalog {
        index: SearchIndex::new(docs),
        captured_notes,
    })
}

fn meetings(docs: &mut Vec<Record>, mut history: History) -> Result<(), ()> {
    for m in history.records {
        let summary = m
            .summary
            .map(|s| {
                join(
                    std::iter::once(s.tldr)
                        .chain(s.decisions)
                        .chain(s.action_items.into_iter().map(|a| a.text))
                        .chain(
                            s.topics
                                .into_iter()
                                .flat_map(|t| std::iter::once(t.title).chain(t.bullets)),
                        ),
                )
            })
            .unwrap_or_default();
        let label = match m.status {
            MeetingStatus::Live => "Live meeting",
            MeetingStatus::Ended => "Meeting",
            MeetingStatus::Failed => "Interrupted meeting",
        };
        docs.push(Record::new(
            &m.id,
            Kind::Meeting,
            &m.title,
            label,
            summary,
            m.updated_at,
        ));
        if let Some(segments) = history.transcripts.remove(&m.id) {
            bruhs_models::validate_transcript_records(&m.id, &segments).map_err(|_| ())?;
            for segment in segments.into_iter().filter(|s| !s.partial) {
                docs.push(Record::new(
                    &m.id,
                    Kind::Transcript,
                    &m.title,
                    "Meeting transcript",
                    segment.text,
                    m.updated_at,
                ));
            }
        }
    }
    if history.transcripts.is_empty() {
        Ok(())
    } else {
        Err(())
    }
}

fn life_records(docs: &mut Vec<Record>, life: LifeContext) {
    let f = life.finance;
    for a in f.accounts {
        docs.push(Record::new(
            a.id,
            Kind::Finance,
            a.name,
            format!("{} account", a.kind.label()),
            a.institution.unwrap_or_default(),
            a.updated_at_ms,
        ));
    }
    for t in f.transactions {
        docs.push(Record::new(
            &t.id,
            Kind::Finance,
            &t.merchant,
            &t.category,
            t.note.as_deref().unwrap_or_default(),
            t.occurred_at_ms,
        ));
    }
    for b in f.budgets {
        docs.push(Record::new(
            b.id,
            Kind::Finance,
            b.category,
            "Monthly budget",
            "",
            f.updated_at_ms,
        ));
    }
    for i in f.income_streams {
        docs.push(Record::new(
            i.id,
            Kind::Finance,
            i.name,
            "Income stream",
            "",
            f.updated_at_ms,
        ));
    }
    for h in f.holdings {
        docs.push(Record::new(
            h.id,
            Kind::Finance,
            h.symbol,
            "Holding",
            h.name,
            h.updated_at_ms,
        ));
    }
    let h = life.health;
    for w in h.workouts {
        docs.push(Record::new(
            w.id,
            Kind::Health,
            w.activity,
            "Workout",
            format!("{} minutes", w.duration_minutes),
            w.occurred_at_ms,
        ));
    }
    for s in h.sleep {
        docs.push(Record::new(
            s.id,
            Kind::Health,
            "Sleep log",
            format!("{} minutes", s.duration_minutes),
            format!("{}% quality", s.quality_percent),
            s.ended_at_ms,
        ));
    }
    for r in h.recovery {
        docs.push(Record::new(
            r.id,
            Kind::Health,
            "Recovery log",
            format!("{}%", r.score_percent),
            r.note.unwrap_or_default(),
            r.recorded_at_ms,
        ));
    }
    for a in h.habits {
        docs.push(Record::new(
            a.id,
            Kind::Health,
            a.title,
            "Habit",
            format!("{} days/week", a.target_days_per_week),
            h.updated_at_ms,
        ));
    }
}
