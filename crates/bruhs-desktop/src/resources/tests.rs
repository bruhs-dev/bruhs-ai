use super::{Pid, Sampler};
#[cfg(unix)]
#[test]
fn thread_sample_contains_only_the_selected_process_tree() {
    let mut child = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let root = Pid::from_u32(child.id());
    let sample = Sampler::default().sample(root);
    let usage = super::process_snapshot(child.id());
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(sample.rows.len(), 1);
    assert_eq!(sample.rows[0].pid, root);
    assert!(usage.is_some_and(|text| text.contains("CPU") && text.contains("RAM")));
}

#[test]
fn sampler_includes_this_process_and_measures_a_second_interval() {
    let mut sampler = Sampler::default();
    let a = sampler.sample(Pid::from_u32(std::process::id()));
    assert!(a
        .rows
        .iter()
        .any(|r| r.pid.as_u32() == std::process::id() && r.depth == 0));
    assert!(a.total.memory > 0 && !a.rates_ready);
    let b = sampler.sample(Pid::from_u32(std::process::id()));
    assert!(b.rates_ready && b.at >= a.at);
    assert_eq!(
        b.total.memory,
        b.rows.iter().map(|r| r.usage.memory).sum::<u64>()
    );
}
