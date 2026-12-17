//! Unified diff pages can begin halfway through a hunk. Only display a line
//! number once a complete header has given us its position.
#[derive(Default)]
pub struct Hunk {
    old: Option<u64>,
    new: Option<u64>,
}
impl Hunk {
    pub fn advance(&mut self, line: &str) -> Option<u64> {
        if let Some(header) = line.strip_prefix("@@ ") {
            let mut parts = header.split_whitespace();
            let parse = |s: &str| s.split(',').next()?.parse::<u64>().ok();
            self.old = parts
                .next()
                .and_then(|s| s.strip_prefix('-'))
                .and_then(parse);
            self.new = parts
                .next()
                .and_then(|s| s.strip_prefix('+'))
                .and_then(parse);
            return None;
        }
        let next = |v: &mut Option<u64>| {
            let before = *v;
            *v = before.and_then(|n| n.checked_add(1));
            before
        };
        match line.as_bytes().first() {
            Some(b'+') => next(&mut self.new),
            Some(b'-') => next(&mut self.old),
            Some(b' ') => {
                next(&mut self.old);
                next(&mut self.new)
            }
            Some(b'\\') => None,
            _ => {
                *self = Self::default();
                None
            }
        }
    }
}

pub fn file_header<'a>(line: &'a str, lines: &mut std::str::Lines<'a>) -> Option<&'a str> {
    let (path, to) = line.strip_prefix("diff --git a/")?.split_once(" b/")?;
    if path.is_empty() || path != to {
        return None;
    }
    let mut rest = lines.clone();
    let mut old = rest.next()?;
    if old.starts_with("index ") {
        old = rest.next()?;
    }
    if old.strip_prefix("--- a/")? != path || rest.next()?.strip_prefix("+++ b/")? != path {
        return None;
    }
    *lines = rest;
    Some(path)
}
