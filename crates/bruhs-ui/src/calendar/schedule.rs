//! Conversion between editable schedules and the saved event source.

use bruhs_models::{
    reactive::{calendar_shape_error, SourceKind, TaskCheckout},
    EpochMs,
};
use bruhs_time::{DateTime, Timestamp};

pub const PROJECT: &str = "Shared project folder";
pub const DEDICATED: &str = "Dedicated worktree";
pub fn workspace_summary(checkout: &TaskCheckout) -> String {
    match checkout {
        TaskCheckout::Project => PROJECT.into(),
        TaskCheckout::Existing { path } => format!("Registered checkout at {path}"),
        TaskCheckout::Worktree {
            base_branch,
            start_from_remote,
        } => {
            let source = if *start_from_remote {
                "prefer remote"
            } else {
                "use local"
            };
            format!("{DEDICATED} · new branches start from {base_branch} ({source})")
        }
    }
}

/// Largest interval that can be converted to and from whole milliseconds via f64.
pub const MAX_EXACT_MS: u64 = (1 << 53) - 1;
/// Match the saved UTC offset when editing within a repeated local hour.
/// A fresh selection uses the first occurrence. Skipped wall times cannot run.
pub fn schedule_occurrence(
    occurrences: bruhs_time::Resolved<bruhs_time::Zoned>,
    saved_offset: Option<bruhs_time::Offset>,
) -> Result<bruhs_time::Zoned, &'static str> {
    use bruhs_time::Resolved;
    match occurrences {
        Resolved::Single(time) => Ok(time),
        Resolved::Ambiguous(a, b) => Ok([a, b]
            .into_iter()
            .find(|time| Some(time.offset()) == saved_offset)
            .unwrap_or_else(|| a.min(b))),
        Resolved::Gap => Err("The clock skips this local time. Choose an earlier or later time."),
    }
}

/// Parse minutes, retaining the exact saved interval if its display is unchanged.
pub fn interval_milliseconds(text: &str, original: &SourceKind) -> Result<u64, String> {
    if let SourceKind::Schedule { every_ms } = original {
        if text.trim()
            == (bruhs_models::num::ToFloatLossy::to_f64_lossy(*every_ms) / 60_000.).to_string()
        {
            return Ok(*every_ms);
        }
    }
    let millis = text.trim().parse::<f64>().unwrap_or(f64::NAN) * 60_000.;
    let millis = millis.round();
    if !(60_000. ..=bruhs_models::num::ToFloatLossy::to_f64_lossy(MAX_EXACT_MS)).contains(&millis) {
        return Err(
            "Enter an interval of at least one minute within the supported clock range.".into(),
        );
    }
    Ok(bruhs_models::num::ToIntSaturating::to_u64_saturating(
        millis,
    ))
}

/// Preserve seconds and the UTC offset when editing a one-time task.
pub fn once_at(local: DateTime, original: Option<EpochMs>) -> Result<SourceKind, String> {
    let saved = original.and_then(|at| {
        bruhs_time::Timestamp::from_millis(at.as_millis()).map(|dt| (at, dt.to_local()))
    });
    if let Some((due_at, dt)) = saved {
        if dt.date() == local.date() && dt.hour() == local.hour() && dt.minute() == local.minute() {
            return Ok(SourceKind::Once { due_at });
        }
    }
    let saved_offset = saved.map(|(_, dt)| dt.offset());
    let at = schedule_occurrence(bruhs_time::Zone::local().resolve(local), saved_offset)?;
    let due_at = bruhs_models::EpochMs::new(at.as_millis()).map_err(|err| err.to_string())?;
    Ok(SourceKind::Once { due_at })
}

/// Display local time for the editable minute of a one-time task.
pub fn local_minute(at: EpochMs) -> Option<String> {
    Timestamp::from_millis(at.as_millis()).map(|time| {
        time.to_local()
            .datetime()
            .format("%Y-%m-%d %H:%M")
            .to_string()
    })
}

/// Select the next whole hour for a new one-time task.
pub fn next_hour() -> EpochMs {
    const HOUR: i64 = 3_600_000;
    let now = EpochMs::now().as_millis();
    EpochMs::new(((now + HOUR - 1) / HOUR) * HOUR).expect("next hour on the system clock")
}
/// `"08:00, 12:30"` → `["08:00", "12:30"]`; blanks between commas are ignored.
pub fn parse_times(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|time| !time.is_empty())
        .map(str::to_string)
        .collect()
}

/// Build a calendar source, or the shape error the owner should see.
pub fn calendar_kind(times: &str, weekdays: &[u8], time_zone: &str) -> Result<SourceKind, String> {
    let times = parse_times(times);
    let mut weekdays = weekdays.to_vec();
    weekdays.sort_unstable();
    weekdays.dedup();
    let time_zone = time_zone.trim();
    if let Some(error) = calendar_shape_error(&times, &weekdays, time_zone) {
        return Err(error);
    }
    Ok(SourceKind::Calendar {
        times,
        weekdays,
        time_zone: time_zone.to_string(),
    })
}
