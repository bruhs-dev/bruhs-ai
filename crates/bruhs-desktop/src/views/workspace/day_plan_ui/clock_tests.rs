use super::{native_day_plan_window, Date, EpochMs};
use bruhs_time::Zone;

#[test]
fn native_planning_date_preserves_boundaries_on_dst_transition_dates() {
    const CHILD: &str = "BRUHS_PLANNING_CLOCK_TEST_CHILD";
    let zone = std::env::var(CHILD)
        .ok()
        .or_else(|| cfg!(windows).then(|| String::from("system")));
    if let Some(zone) = zone {
        for (month, day, la_start, la_end) in [
            (3, 8, 1_772_956_800_000_i64, 1_773_039_600_000_i64),
            (11, 1, 1_793_516_400_000_i64, 1_793_606_400_000_i64),
        ] {
            let date = Date::new(2026, month, day).unwrap();
            let window = native_day_plan_window(date).unwrap();
            let (start, end) = if zone == "America/Los_Angeles" {
                (la_start, la_end)
            } else if zone == "system" {
                let local = |hour| {
                    Zone::local()
                        .resolve(date.and_hms(hour, 0, 0).unwrap())
                        .single()
                        .unwrap()
                        .as_millis()
                };
                (local(9), local(18))
            } else {
                (
                    bruhs_time::DateTime::new(2026, month, day, 0, 0, 0)
                        .expect("a valid date")
                        .in_zone(&bruhs_time::Zone::UTC)
                        .single()
                        .unwrap()
                        .as_millis(),
                    bruhs_time::DateTime::new(2026, month, day + 1, 0, 0, 0)
                        .expect("a valid date")
                        .in_zone(&bruhs_time::Zone::UTC)
                        .single()
                        .unwrap()
                        .as_millis(),
                )
            };
            assert_eq!(
                window.start_at_ms,
                EpochMs::saturating_from_i64(start).as_f64(),
                "{zone} {date}"
            );
            assert_eq!(
                window.end_at_ms,
                EpochMs::saturating_from_i64(end).as_f64(),
                "{zone} {date}"
            );
        }
        return;
    }
    // TZ is per child process, never mutated in the parallel test runner.
    let full_name = concat!(
        module_path!(),
        "::native_planning_date_preserves_boundaries_on_dst_transition_dates"
    );
    let (_, name) = full_name.split_once("::").unwrap();
    for zone in ["America/Los_Angeles", "UTC"] {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env(CHILD, zone)
            .env("TZ", zone)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{zone}: {} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            String::from_utf8_lossy(&result.stdout).contains("1 passed; 0 failed"),
            "The timezone child must execute the selected native test."
        );
    }
}
