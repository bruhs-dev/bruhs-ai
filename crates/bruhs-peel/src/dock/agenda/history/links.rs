use super::*;
use bruhs_models::TranscriptSegment;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Stamp {
    id: String,
    start: u32,
    end: u32,
}

impl From<&TranscriptSegment> for Stamp {
    fn from(s: &TranscriptSegment) -> Self {
        Self {
            id: s.id.clone(),
            start: s.start_ms,
            end: s.end_ms,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(in crate::dock) struct MeetingKey {
    id: String,
    started: u64,
    segment: Option<Stamp>,
}

impl MeetingKey {
    pub(in crate::dock) fn encode(
        id: &str,
        started: f64,
        segment: Option<&TranscriptSegment>,
    ) -> Result<String, ()> {
        serde_json::to_string(&Self {
            id: id.to_owned(),
            started: started.to_bits(),
            segment: segment.map(Stamp::from),
        })
        .map_err(|_| ())
    }
}

pub(super) struct Destination {
    pub(super) id: String,
    pub(super) started: Option<f64>,
    pub(super) passage: Option<Passage>,
}

impl Destination {
    pub(super) fn from_search(key: &str, body: Option<&str>) -> Result<Self, String> {
        let unavailable = "This meeting is no longer available.";
        let key: MeetingKey = serde_json::from_str(key).map_err(|_| unavailable)?;
        let passage = match (key.segment, body) {
            (Some(stamp), Some(text)) => Some(Passage {
                stamp,
                quote: text.to_owned(),
                decision: false,
            }),
            (None, None) => None,
            _ => return Err(unavailable.into()),
        };
        Ok(Self {
            id: key.id,
            started: Some(f64::from_bits(key.started)),
            passage,
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Passage {
    stamp: Stamp,
    pub(super) quote: String,
    pub(super) decision: bool,
}

impl Passage {
    pub(super) fn id(&self) -> &str {
        &self.stamp.id
    }
    pub(super) fn available(&self, recording: &detail::Recording) -> bool {
        if self.decision {
            recording.sources.passages.contains(self)
        } else {
            recording.segments.iter().any(|s| {
                s.id == self.stamp.id
                    && s.start_ms == self.stamp.start
                    && s.end_ms == self.stamp.end
                    && s.text == self.quote
            })
        }
    }
}

const LIST_SOURCES: Key = "meeting-decision-sources";

#[derive(Default, Clone)]
pub(super) struct Sources {
    rows: Rows,
    passages: Arc<[Passage]>,
}

impl Sources {
    pub(super) fn new(meeting: &Meeting, segments: &[TranscriptSegment]) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let Some(summary) = &meeting.summary else {
            return Self::default();
        };
        let single = summary.decisions.len() == 1;
        let mut passages = Vec::new();
        let mut rows = Vec::new();
        for text in &summary.decisions {
            let Some((_, s)) = TranscriptSegment::find_excerpt(segments, text) else {
                continue;
            };
            let key = NEXT.fetch_add(1, Ordering::Relaxed);
            let quote = text.trim();
            let description = if single {
                format!("Go to transcript • {quote}")
            } else {
                quote.to_owned()
            };
            rows.push(Item::new(key, s.time_label()).detail(description));
            passages.push(Passage {
                stamp: s.into(),
                quote: quote.to_owned(),
                decision: true,
            });
        }
        Self {
            rows: Rows::new(rows)
                .expect("Unique meeting decision targets")
                .with_cells(36, move |item, theme| {
                    row([
                        label("decision-timestamp", item.label.as_ref())
                            .control_style(ControlStyle {
                                text: peel::TextStyle {
                                    foreground: Some(appearance::fruit(0x8acafa, 0x225b96)),
                                    ..theme.body
                                },
                                ..Default::default()
                            })
                            .width(74),
                        label(
                            "decision-quote",
                            if single {
                                "Go to transcript"
                            } else {
                                item.detail.as_deref().unwrap_or_default()
                            },
                        )
                        .control_style(ControlStyle {
                            text: theme.body,
                            ..Default::default()
                        }),
                    ])
                    .padding_xy(12, 5)
                    .center_items()
                    .gap(4)
                }),
            passages: passages.into(),
        }
    }

    pub(super) fn get(&self, key: u64) -> Option<Passage> {
        self.passages.get(self.rows.position(key)?).cloned()
    }

    pub(super) fn restore(&self, selected: &Passage, cx: &mut Context<Action>) -> bool {
        let Some(index) = self.passages.iter().position(|p| p == selected) else {
            return false;
        };
        cx.select(LIST_SOURCES, self.rows.items()[index].id);
        cx.focus(LIST_SOURCES);
        true
    }

    pub(super) fn view(&self) -> Option<View<Action>> {
        let count = u16::try_from(self.passages.len().min(3)).ok()?;
        if count == 0 {
            return None;
        }
        let list = list_box(
            LIST_SOURCES,
            "Go to decision in transcript",
            self.rows.clone(),
            |key| command(Command::Decision(key)),
        );
        if count == 1 {
            return Some(list.height(41));
        }
        Some(
            column([
                label("meeting-decision-label", "Decision sources").height(24),
                list,
            ])
            .height(35 + count * 36)
            .gap(6),
        )
    }
}
