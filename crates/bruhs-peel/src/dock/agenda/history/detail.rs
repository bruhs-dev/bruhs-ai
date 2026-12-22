use super::*;
mod page;
use bruhs_models::{
    logic::find::{cycle, search_texts, TextHit},
    TranscriptSegment,
};
use library::load::{meeting_records, workspace, Object};
use serde::Deserialize;

pub(super) const LOAD: Key = "meeting-transcript-read";
pub(super) const SOURCES: Key = "meeting-decision-read";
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

pub(crate) struct Recording {
    pub(super) sources: links::Sources,
    pub(super) meeting: Arc<Meeting>,
    pub(super) segments: Arc<[TranscriptSegment]>,
}

pub(super) fn load(path: &Path, id: &str, started: f64) -> Result<Arc<Recording>, ()> {
    let cache = workspace::<Workspace>(path)?.meeting_cache.0;
    let meeting = cache
        .records
        .into_iter()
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
    Ok(Arc::new(Recording {
        sources: links::Sources::new(&meeting, &segments),
        meeting: Arc::new(meeting),
        segments: segments.into(),
    }))
}

fn speaker_color(slot: bruhs_models::ColorIndex) -> peel::Rgb {
    use bruhs_models::ColorIndex::*;
    let pandan = appearance::fruit(0x7fcc6e, 0x245521);
    match slot {
        Me => appearance::fruit(0xe864a3, 0x993567),
        Them => pandan,
        Cluster(n) => match n % 4 {
            0 => pandan,
            1 => appearance::danger_text(),
            2 => appearance::fruit(0x5b9adf, 0x225b96),
            _ => appearance::fruit(bruhs_ui::tokens::DURIAN_300_DARK, 0x705009),
        },
        Unknown => peel::Rgb::from_hex(appearance::prose().palette.text[2]),
    }
}

struct Preview {
    body: TextSnapshot,
    height: u16,
}

impl Recording {
    fn preview(&self) -> Preview {
        let theme = appearance::theme();
        let mut body = TextBuffer::default();
        let mut remaining = 1200;
        let mut lines = 0u16;
        for (index, segment) in self.segments.iter().take(6).enumerate() {
            if index > 0 {
                body.push("\n");
            }
            if index == 0 || self.segments[index - 1].speaker_id != segment.speaker_id {
                let speaker = bruhs_models::SpeakerIdentity::resolve(
                    segment.speaker_id.as_deref(),
                    &self.meeting.speakers,
                );
                let name = speaker.display.chars().take(72).collect::<String>();
                body.push_styled(
                    &name,
                    peel::TextStyle {
                        font: appearance::medium(),
                        foreground: Some(speaker_color(speaker.color_index)),
                        ..theme.body
                    },
                );
                body.push("\n");
                lines += 1;
            }
            body.push_styled(&format!("{}  ", segment.time_label()), theme.secondary);
            let excerpt = segment.text.chars().take(remaining).collect::<String>();
            lines += appearance::wrapped_lines(&excerpt, 530., 8.);
            body.push(&excerpt);
            remaining -= excerpt.chars().count();
            if remaining == 0 || index == 5 {
                if index + 1 < self.segments.len() || excerpt.len() < segment.text.len() {
                    body.push("…");
                }
                break;
            }
        }
        Preview {
            body: body.snapshot(),
            height: if lines == 0 {
                0
            } else {
                (24 + lines * 19).clamp(84, 188)
            },
        }
    }
}

struct Segment {
    offset: usize,
    #[cfg(target_os = "macos")]
    row: usize,
    #[cfg(target_os = "macos")]
    units: std::ops::Range<usize>,
}

struct Transcript {
    editable: bool,
    snapshot: TextSnapshot,
    recording: Arc<Recording>,
    starts: HashMap<String, Segment>,
}

impl Transcript {
    fn render(meeting: &Record, recording: Arc<Recording>) -> Self {
        let segments = &recording.segments;
        let theme = appearance::theme();
        let mut text = TextBuffer::default();
        text.push_styled(&meeting.title, theme.heading);
        let mut start = meeting.title.chars().count();
        let mut starts = HashMap::new();
        for (index, segment) in segments.iter().enumerate() {
            if index == 0 || segments[index - 1].speaker_id != segment.speaker_id {
                let speaker = bruhs_models::SpeakerIdentity::resolve(
                    segment.speaker_id.as_deref(),
                    &recording.meeting.speakers,
                );
                let style = peel::TextStyle {
                    font: appearance::medium(),
                    foreground: Some(speaker_color(speaker.color_index)),
                    ..theme.body
                };
                text.push("\n\n");
                text.push_styled(&speaker.display, style);
                start += 2 + speaker.display.chars().count();
            }
            let prefix = format!("\n{}  ", segment.time_label());
            #[cfg(target_os = "macos")]
            let first = {
                text.push("\n");
                let first = text.snapshot().utf16_len();
                text.set_paragraph(Some(peel::Paragraph {
                    first_line_inset: Some(6),
                    inset: 54,
                    before: 4,
                    after: 3,
                    line_height: 22,
                    ..Default::default()
                }));
                text.push_styled(prefix.trim_start(), theme.secondary);
                text.push_styled(&segment.text, theme.body);
                first
            };
            #[cfg(not(target_os = "macos"))]
            {
                text.push_styled(&prefix, theme.secondary);
                text.push(&segment.text);
            }
            start += prefix.chars().count();
            let offset = start;
            start += segment.text.chars().count();
            if let Some(confidence) = segment.speaker_confidence.filter(|c| *c < 0.85) {
                let hint = format!("  ·  {:.0}% speaker match", (confidence * 100.).trunc());
                text.push_styled(&hint, theme.secondary);
                start += hint.chars().count();
            }
            #[cfg(target_os = "macos")]
            text.set_paragraph(None);
            starts.insert(
                segment.id.clone(),
                Segment {
                    offset,
                    #[cfg(target_os = "macos")]
                    row: index,
                    #[cfg(target_os = "macos")]
                    units: first..text.snapshot().utf16_len(),
                },
            );
        }
        if segments.is_empty() {
            text.push("\n\nNo transcript has been saved for this meeting yet.");
        }
        Self {
            editable: speakers::available(&recording),
            snapshot: text.snapshot(),
            recording,
            starts,
        }
    }

    fn find(&self, query: &str) -> Vec<TextHit> {
        let sources = self
            .recording
            .segments
            .iter()
            .map(|s| (s.id.as_str(), s.text.as_str()))
            .collect::<Vec<_>>();
        let mut hits = search_texts(query, &sources);
        for hit in &mut hits {
            let offset = self.starts[&hit.source_id].offset;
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
    pub(super) services: actions::State,
    pub(super) saved: bool,
    pub(super) showing: bool,
    pub(super) tasks: tasks::LinkedTasks,
    preview: Option<Preview>,
    transcript: Option<Result<Transcript, &'static str>>,
    query: String,
    sources: links::Sources,
    target: Option<links::Passage>,
    origin: Option<links::Passage>,
    hits: Vec<TextHit>,
    current: usize,
    located: bool,
    pub(super) speakers_enabled: bool,
    pub(super) panel: Option<Box<speakers::Panel>>,
}

impl Detail {
    pub(super) fn new(record: Arc<Record>, row: u64) -> Self {
        Self {
            summary: record.document(),
            services: Default::default(),
            saved: false,
            record,
            row,
            showing: false,
            tasks: Default::default(),
            transcript: None,
            preview: None,
            query: String::new(),
            sources: Default::default(),
            target: None,
            origin: None,
            hits: vec![],
            current: 0,
            located: false,
            speakers_enabled: false,
            panel: None,
        }
    }
    pub(super) fn set_record(&mut self, record: Arc<Record>) {
        if record.summary != self.record.summary {
            self.sources = Default::default();
            self.origin = None;
        }
        if let Some(Ok(transcript)) = &mut self.transcript {
            transcript.recording = Arc::new(Recording {
                sources: self.sources.clone(),
                meeting: record.source.clone(),
                segments: transcript.recording.segments.clone(),
            });
        }
        self.record = record;
        self.summary = self.record.document();
    }
    pub(super) fn preview_saved(&mut self, recording: &Recording) {
        if self.transcript.is_none() && !self.showing {
            self.sources = recording.sources.clone();
            self.preview = Some(recording.preview());
        }
    }
    pub(super) fn inspect_entry(
        &mut self,
        library: &library::Library,
        allowed: bool,
        cx: &mut Context<Action>,
    ) {
        if allowed && library.meeting_host.is_some() {
            self.inspect_saved(library, cx);
        } else if let Some(path) = &library.source {
            self.inspect_decisions(path, cx);
        }
    }
    pub(super) fn inspect_decisions(&self, path: &Path, cx: &mut Context<Action>) {
        if self
            .record
            .summary
            .as_ref()
            .is_none_or(|s| s.decisions.is_empty())
        {
            return;
        }
        let path = path.to_owned();
        let record = self.record.clone();
        cx.latest(SOURCES, move || {
            command(Command::Sources(load(&path, &record.id, record.started)))
        });
    }
    pub(super) fn decision(&mut self, key: u64, path: &Path, cx: &mut Context<Action>) {
        if self.showing || !self.saved {
            return;
        }
        if let Some(target) = self.sources.get(key) {
            self.reveal(target, path, cx);
        }
    }
    pub(super) fn reveal(&mut self, target: links::Passage, path: &Path, cx: &mut Context<Action>) {
        self.target = Some(target);
        self.transcript = None;
        self.show(path, cx);
    }
    pub(super) fn show(&mut self, path: &Path, cx: &mut Context<Action>) {
        self.showing = true;
        if matches!(self.transcript, Some(Ok(_))) {
            if self.located {
                self.clear_find();
            }
            cx.focus(FIND);
            return;
        }
        cx.cancel(SOURCES);
        let path = path.to_owned();
        let id = self.record.id.clone();
        let started = self.record.started;
        self.transcript = None;
        cx.latest(LOAD, move || {
            command(Command::Transcript(load(&path, &id, started)))
        });
        cx.focus("meeting-transcript-tab");
    }
    fn clear_find(&mut self) {
        self.located = false;
        self.query.clear();
        self.hits.clear();
        self.current = 0;
    }

    #[cfg(target_os = "macos")]
    fn location(&self) -> Option<String> {
        let transcript = self.transcript.as_ref()?.as_ref().ok()?;
        let hit = self.hits.get(self.current)?;
        let index = transcript.starts.get(&hit.source_id)?.row;
        let segment = transcript.recording.segments.get(index)?;
        let speaker = bruhs_models::SpeakerIdentity::resolve(
            segment.speaker_id.as_deref(),
            &transcript.recording.meeting.speakers,
        );
        Some(format!("{} · {}", segment.time_label(), speaker.display))
    }

    fn feedback(&self) -> String {
        let count = self.count();
        #[cfg(target_os = "macos")]
        if let Some(position) = self.location() {
            return format!("{count}, {position}");
        }
        count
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
    fn loaded(&mut self, result: Result<Arc<Recording>, ()>, cx: &mut Context<Action>) {
        let target = self.target.take();
        let recording = match result {
            Err(()) => Err("Couldn’t read this transcript. Select Transcript to retry."),
            Ok(r)
                if target.as_ref().is_some_and(|p| {
                    !p.available(&r) || (p.decision && r.meeting.summary != self.record.summary)
                }) =>
            {
                Err("This passage changed. Select Transcript to read the latest version.")
            }
            Ok(r) => Ok(r),
        };
        let recording = match recording {
            Ok(r) => r,
            Err(message) => {
                self.transcript = Some(Err(message));
                self.clear_find();
                self.preview = None;
                self.sources = Default::default();
                cx.announce(message);
                cx.focus("meeting-transcript-tab");
                return;
            }
        };
        if recording.meeting.summary == self.record.summary {
            self.sources = recording.sources.clone();
        }
        self.preview = Some(recording.preview());
        self.transcript = Some(Ok(Transcript::render(&self.record, recording)));
        if let Some(passage) = &target {
            self.query.clone_from(&passage.quote);
        }
        self.find();
        if let Some(passage) = target {
            if let Some(index) = self
                .hits
                .iter()
                .position(|hit| hit.source_id == passage.id())
            {
                self.current = index;
                #[cfg(target_os = "macos")]
                {
                    self.located = true;
                    cx.announce(&self.feedback());
                }
                if passage.decision {
                    self.origin = Some(passage);
                    cx.focus(BODY);
                    return;
                }
            } else {
                self.hits.clear();
                cx.announce("This passage has changed.");
            }
        }
        cx.focus(FIND);
    }
    pub(super) fn update(&mut self, cmd: Command, cx: &mut Context<Action>) {
        match cmd {
            Command::Summary if self.showing => {
                self.showing = false;
                let source = self.origin.take().or(self.target.take());
                cx.cancel(LOAD);
                if !source.is_some_and(|p| p.decision && self.sources.restore(&p, cx)) {
                    cx.focus("meeting-summary");
                }
            }
            Command::Transcript(result) if self.showing && self.transcript.is_none() => {
                self.loaded(result, cx);
            }
            Command::Sources(Ok(recording)) if recording.meeting == self.record.source => {
                self.sources = recording.sources.clone();
                self.preview = Some(recording.preview());
            }
            Command::Find(value) if self.showing => {
                if cfg!(target_os = "macos") && value.is_empty() {
                    self.clear_find();
                    cx.focus(FIND);
                } else if !cfg!(target_os = "macos") || self.query != value {
                    self.located = false;
                    self.query = value;
                    self.find();
                }
            }
            Command::Step(forward) if self.showing => {
                self.current = cycle(self.hits.len(), self.current, forward);
                cx.announce(&self.feedback());
                cx.focus(FIND);
            }
            _ => {}
        }
    }
    pub(super) fn edit_speaker(
        &mut self,
        edit: speakers::Edit,
        service: Option<(&Path, &Arc<dyn crate::SpeakerHost>)>,
        cx: &mut Context<Action>,
    ) {
        let Some(Ok(text)) = &self.transcript else {
            return;
        };
        if !self.showing {
            return;
        }
        let Some(panel) = &mut self.panel else {
            if service.is_some() && matches!(edit, speakers::Edit::Open) {
                self.panel = speakers::Panel::open(text.recording.clone(), cx).map(Box::new);
            }
            return;
        };
        match panel.update(edit, service, cx) {
            speakers::Outcome::Stay => return,
            speakers::Outcome::Close => {}
            speakers::Outcome::Updated(meeting) => {
                let mut record = (*self.record).clone();
                record.source = meeting.clone();
                self.record = Arc::new(record);
                let data = Arc::new(Recording {
                    meeting,
                    sources: self.sources.clone(),
                    segments: text.recording.segments.clone(),
                });
                self.preview = Some(data.preview());
                self.transcript = Some(Ok(Transcript::render(&self.record, data)));
                let current = self.current;
                self.find();
                self.current = current.min(self.hits.len().saturating_sub(1));
                cx.announce("Speaker updated.");
            }
        }
        self.panel = None;
        cx.focus(speakers::OPEN);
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
        if let Some(panel) = &self.panel {
            return panel.view(compact);
        }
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
            let mut actions = vec![button(
                "meeting-new-linked-note",
                "New linked note",
                notes::new_action(self.row),
            )
            .enabled(!self.showing || self.transcript.is_some())];
            if self.showing
                && self.speakers_enabled
                && matches!(&self.transcript,Some(Ok(text)) if text.editable)
            {
                actions.push(button(
                    speakers::OPEN,
                    "Speakers",
                    command(Command::Speaker(speakers::Edit::Open)),
                ));
            }
            body.push(row(actions).gap(6).height(32));
        }
        if !self.showing {
            body.push(document(
                "meeting-summary",
                "Saved meeting summary",
                self.summary.clone(),
            ));
            if let Some(list) = self.tasks.view() {
                body.push(list);
            }
        } else {
            self.transcript_section(compact, &mut body);
        }
        column(body)
            .padding(if compact { 8 } else { 16 })
            .gap(8)
            .background(appearance::theme().surface)
            .corner_radius(12)
    }

    fn transcript_section(&self, compact: bool, body: &mut Vec<View<Action>>) {
        match &self.transcript {
            None => body.push(label("meeting-transcript-loading", "Reading transcript…")),
            Some(Err(message)) => body.push(label("meeting-transcript-error", *message)),
            Some(Ok(text)) => {
                let mut field = peel::input(FIND, "Find in transcript", &self.query, |value| {
                    command(Command::Find(value))
                })
                .on_submit(command(Command::Step(true)))
                .on_arrows(command(Command::Step(false)), command(Command::Step(true)));
                if cfg!(target_os = "macos") && !self.query.is_empty() {
                    let clear = command(Command::Find(String::new()));
                    field = row([
                        field.on_cancel(clear.clone()),
                        button("meeting-find-clear", "Clear", clear)
                            .accessibility("Clear transcript search")
                            .width(54),
                    ])
                    .gap(4);
                }
                #[cfg(target_os = "macos")]
                {
                    let mut caption =
                        vec![heading("meeting-transcript-heading", "Transcript").width(136)];
                    if let Some(position) = self.location() {
                        caption.push(label("meeting-find-position", position).control_style(
                            ControlStyle {
                                text: appearance::theme().secondary,
                                truncate_tail: true,
                                accessibility_label: Some(self.feedback()),
                                ..Default::default()
                            },
                        ));
                    }
                    body.push(row(caption).gap(8).center_items().height(24));
                }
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
                            search_match: self.hits.get(self.current).map(|hit| hit.start..hit.end),
                            #[cfg(target_os = "macos")]
                            search_passage: self.hits.get(self.current).map(|hit| {
                                peel::SearchOutline {
                                    range: text.starts[&hit.source_id].units.clone(),
                                    ink: if appearance::theme().dark {
                                        peel::Rgb(255, 255, 255)
                                    } else {
                                        peel::Rgb(0, 0, 0)
                                    },
                                    after: 0,
                                }
                            }),
                            ..Default::default()
                        }),
                );
            }
        }
    }
}
