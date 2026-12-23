use super::*;
use bruhs_models::{
    logic::find::{cycle, search_texts, TextHit},
    TranscriptSegment,
};
use library::load::{meeting_records, workspace, Object};
use serde::Deserialize;

pub(super) const LOAD: Key = "meeting-transcript-read";
const FIND: Key = "meeting-find";
const BODY: Key = "meeting-transcript";

#[derive(Default, Deserialize)]
#[serde(default)]
struct Workspace {
    meeting_cache: Object<Cache>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Cache {
    #[serde(deserialize_with = "meeting_records")]
    records: Vec<Meeting>,
    transcripts: HashMap<String, Box<serde_json::value::RawValue>>,
}

fn load(path: &Path, id: &str, started: f64) -> Result<Arc<[TranscriptSegment]>, ()> {
    let cache = workspace::<Workspace>(path)?.meeting_cache.0;
    cache
        .records
        .iter()
        .find(|m| m.id == id && m.started_at_ms == started)
        .ok_or(())?;
    let mut segments: Vec<TranscriptSegment> = cache
        .transcripts
        .get(id)
        .map(|value| serde_json::from_str(value.get()))
        .transpose()
        .map_err(|_| ())?
        .unwrap_or_default();
    bruhs_models::validate_transcript_records(id, &segments).map_err(|_| ())?;
    segments.retain(|s| !s.partial);
    segments.sort_by_key(|s| s.start_ms);
    Ok(segments.into())
}

struct Transcript {
    snapshot: TextSnapshot,
    segments: Arc<[TranscriptSegment]>,
    starts: HashMap<String, usize>,
}

impl Transcript {
    fn render(meeting: &Record, segments: Arc<[TranscriptSegment]>) -> Self {
        let theme = appearance::theme();
        let mut text = TextBuffer::default();
        text.push_styled(&meeting.title, theme.heading);
        let mut start = meeting.title.chars().count();
        let mut starts = HashMap::new();
        for segment in segments.iter() {
            let prefix = format!("\n\n{}  ", segment.time_label());
            text.push_styled(&prefix, theme.secondary);
            start += prefix.len();
            starts.insert(segment.id.clone(), start);
            text.push(&segment.text);
            start += segment.text.chars().count();
        }
        if segments.is_empty() {
            text.push("\n\nNo transcript has been saved for this meeting yet.");
        }
        Self {
            snapshot: text.snapshot(),
            segments,
            starts,
        }
    }

    fn find(&self, query: &str) -> Vec<TextHit> {
        let sources = self
            .segments
            .iter()
            .map(|s| (s.id.as_str(), s.text.as_str()))
            .collect::<Vec<_>>();
        let mut hits = search_texts(query, &sources);
        for hit in &mut hits {
            let offset = self.starts[&hit.source_id];
            hit.start += offset;
            hit.end += offset;
        }
        hits
    }
}

pub(in crate::dock::agenda) struct Detail {
    pub(super) record: Arc<Record>,
    pub(super) row: u64,
    summary: TextSnapshot,
    showing: bool,
    transcript: Option<Result<Transcript, ()>>,
    pub(super) query: String,
    hits: Vec<TextHit>,
    current: usize,
}

impl Detail {
    pub(super) fn new(record: Arc<Record>, row: u64) -> Self {
        Self {
            summary: record.document(),
            record,
            row,
            showing: false,
            transcript: None,
            query: String::new(),
            hits: vec![],
            current: 0,
        }
    }
    pub(super) fn show(&mut self, path: &Path, cx: &mut Context<Action>) {
        self.showing = true;
        if matches!(self.transcript, Some(Ok(_))) {
            cx.focus(FIND);
            return;
        }
        let path = path.to_owned();
        let id = self.record.id.clone();
        let started = self.record.started;
        self.transcript = None;
        cx.latest(LOAD, move || {
            command(Command::Transcript(load(&path, &id, started)))
        });
        cx.focus("meeting-transcript-tab");
    }
    fn find(&mut self) {
        let Some(Ok(text)) = &self.transcript else {
            return;
        };
        self.hits = text.find(&self.query);
        self.current = 0;
    }
    fn count(&self) -> String {
        if self.query.is_empty() {
            String::new()
        } else if self.hits.is_empty() {
            "No matches".into()
        } else {
            format!("{} of {}", self.current + 1, self.hits.len())
        }
    }
    pub(super) fn update(&mut self, cmd: Command, cx: &mut Context<Action>) {
        match cmd {
            Command::Summary => {
                self.showing = false;
                cx.cancel(LOAD);
                cx.focus("meeting-summary");
            }
            Command::Transcript(result) if self.showing && self.transcript.is_none() => {
                let ok = result.is_ok();
                self.transcript =
                    Some(result.map(|segments| Transcript::render(&self.record, segments)));
                self.find();
                if ok {
                    if !self.query.is_empty() && self.hits.is_empty() {
                        cx.announce("This passage has changed.");
                    }
                    cx.focus(FIND);
                } else {
                    cx.announce("Couldn’t read this transcript.");
                    cx.focus("meeting-transcript-tab");
                }
            }
            Command::Find(value) if self.showing => {
                self.query = value;
                self.find();
            }
            Command::Step(forward) if self.showing => {
                self.current = cycle(self.hits.len(), self.current, forward);
                cx.announce(&self.count());
                cx.focus(FIND);
            }
            _ => {}
        }
    }
    pub(super) fn restore_focus(&self, cx: &mut Context<Action>) {
        cx.focus(if !self.showing {
            "meeting-summary"
        } else if matches!(self.transcript, Some(Ok(_))) {
            FIND
        } else {
            "meeting-transcript-tab"
        });
    }
    pub(super) fn view(&self, compact: bool, writable: bool) -> View<Action> {
        let title = row([
            appearance::controls().segmented_fit(
                "meeting-sections",
                appearance::theme().surface,
                [
                    (
                        "meeting-summary-tab",
                        "Summary",
                        command(Command::Summary),
                        !self.showing,
                    ),
                    (
                        "meeting-transcript-tab",
                        "Transcript",
                        command(Command::ShowTranscript),
                        self.showing,
                    ),
                ],
            ),
            spacer(),
            button("meeting-summary-close", "Close", command(Command::Close)).width(64),
        ])
        .height(32)
        .gap(4);
        let mut body = vec![title];
        if writable && bruhs_models::ids::validate_id(&self.record.id).is_ok() {
            body.push(
                button(
                    "meeting-new-linked-note",
                    "New linked note",
                    notes::new_action(self.row),
                )
                .enabled(!self.showing || self.transcript.is_some())
                .height(32),
            );
        }
        if !self.showing {
            body.push(document(
                "meeting-summary",
                "Saved meeting summary",
                self.summary.clone(),
            ));
        } else {
            match &self.transcript {
                None => body.push(label("meeting-transcript-loading", "Reading transcript…")),
                Some(Err(())) => body.push(label(
                    "meeting-transcript-error",
                    "Couldn’t read this transcript. Select Transcript to retry.",
                )),
                Some(Ok(text)) => {
                    let field = peel::input(FIND, "Find in transcript", &self.query, |value| {
                        command(Command::Find(value))
                    })
                    .on_submit(command(Command::Step(true)))
                    .on_arrows(command(Command::Step(false)), command(Command::Step(true)));
                    let steps = row([
                        label("meeting-find-count", self.count()).width(92),
                        button(
                            "meeting-find-previous",
                            "Previous",
                            command(Command::Step(false)),
                        )
                        .width(76)
                        .enabled(!self.hits.is_empty()),
                        button("meeting-find-next", "Next", command(Command::Step(true)))
                            .width(54)
                            .enabled(!self.hits.is_empty()),
                    ])
                    .gap(4)
                    .height(30);
                    if compact {
                        body.extend([field.height(30), steps]);
                    } else {
                        body.push(row([field, steps.width(230)]).gap(8).height(30));
                    }
                    body.push(
                        document(BODY, "Saved meeting transcript", text.snapshot.clone())
                            .control_style(ControlStyle {
                                search_match: self
                                    .hits
                                    .get(self.current)
                                    .map(|hit| hit.start..hit.end),
                                ..Default::default()
                            }),
                    );
                }
            }
        }
        column(body)
            .padding(if compact { 8 } else { 16 })
            .gap(8)
            .background(appearance::theme().surface)
            .corner_radius(12)
    }
}
