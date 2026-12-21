use super::rules::Rule;

pub fn counter(_stage: usize) -> Rule {
    Rule {
        step: 1,
        reset: 0,
        limit: u32::MAX,
    }
}
