//! Prompt template + transcript formatter for the meeting summarizer.
//! The prompt asks Claude to return JSON matching MeetingSummary's shape.

use bruhs_models::TranscriptSegment;

/// Include speaker labels as JSON strings so newlines/quotes remain data.
pub fn format_labeled_transcript(
    segments: &[TranscriptSegment],
    speakers: &[bruhs_models::Speaker],
) -> String {
    let labels: std::collections::HashMap<_, _> = speakers
        .iter()
        .map(|speaker| (speaker.id.as_str(), speaker.label.as_str()))
        .collect();
    let mut out = String::new();
    for segment in segments {
        let label = segment
            .speaker_id
            .as_deref()
            .and_then(|id| labels.get(id).copied());
        let row = serde_json::json!({"start_ms": segment.start_ms, "speaker_label": label, "text": segment.text});
        out.push_str(&row.to_string());
        out.push('\n');
    }
    out
}

/// Format the meeting transcript as a single string for the LLM.
/// Each segment becomes `[mm:ss] text` on its own line.
pub fn format_transcript(segments: &[TranscriptSegment]) -> String {
    let mut buf = String::with_capacity(segments.len() * 64);
    for seg in segments {
        let total_secs = seg.start_ms / 1000;
        let mm = total_secs / 60;
        let ss = total_secs % 60;
        buf.push_str(&format!("[{mm:02}:{ss:02}] {}\n", seg.text.trim()));
    }
    buf
}

/// Build the full prompt: instructions + transcript. The instructions
/// ask for a JSON object matching MeetingSummary's wire shape.
///
/// When `extract_observations` is false the per_person_observations section
/// is omitted entirely — the model is not asked for it and no tokens are
/// spent on observation extraction.
pub fn build_prompt(transcript: &str, extract_observations: bool) -> String {
    let obs_schema = if extract_observations {
        r#",
  "per_person_observations": [
    {
      "speaker_label": "speaker label exactly as in transcript",
      "kind": "tone | topic | decision | action_item_owner | quote",
      "text": "1-2 sentence observation"
    }
  ]"#
    } else {
        ""
    };

    let obs_guidelines = if extract_observations {
        r#"
After the summary fields, also extract per-person observations:

  "per_person_observations": [
    {
      "speaker_label": "Me" | "Them" | "<user-renamed-label>",
      "kind": "tone" | "topic" | "decision" | "action_item_owner" | "quote",
      "text": "<1-2 sentence observation>"
    }
  ]

Guidelines for per_person_observations:
- 0-8 observations per person; pick the most distinctive moments
- Use the EXACT speaker_label as it appears in the transcript
- For "tone", capture how they were communicating (e.g., "skeptical about
  rollout", "enthusiastic about the design"), not what they said
- For "topic", capture subject-matter interests they showed
- For "decision", capture decisions they advocated or owned
- For "action_item_owner", capture items they committed to
- For "quote", capture a single notable verbatim line
- Omit the field entirely if no observations are warranted
"#
    } else {
        ""
    };

    format!(
        r#"You are summarizing a meeting transcript. The transcript was produced by
automatic speech recognition (Whisper) so it may have minor errors —
infer intent, don't transcribe literally.

Return ONLY a JSON object with this exact schema. No markdown, no
prose outside the JSON.

{{
  "tldr": "1-3 sentence summary of what the meeting was about and the outcome",
  "action_items": [
    {{
      "text": "what needs to be done",
      "assignee_person_id": null,
      "due_hint": null
    }}
  ],
  "decisions": [
    "concrete decision made during the meeting"
  ],
  "topics": [
    {{
      "title": "topic name",
      "bullets": ["sub-point", "sub-point"]
    }}
  ]{obs_schema}
}}

Rules:
- If there were no action items, return an empty array for action_items.
- Same for decisions and topics. Always include all four keys.
- `due_hint` is a free-form string like "by Friday" or "before launch" when the
  transcript mentions a deadline. Otherwise null.
- `assignee_person_id` is always null in this phase.
{obs_guidelines}
Transcript:

{transcript}"#
    )
}

#[cfg(test)]
mod tests;
