use super::logic;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub step: u32,
    pub reset: u32,
    pub limit: u32,
}

impl Rule {
    pub fn next(self, count: u32) -> u32 {
        count.saturating_add(self.step).min(self.limit).max(count)
    }

    pub fn label(self) -> String {
        match self.step {
            1 => "Add one".to_string(),
            n => format!("Add {n}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules(pub [Rule; 3]);

impl Default for Rules {
    fn default() -> Self {
        Self(std::array::from_fn(logic::counter))
    }
}

impl Rules {
    pub fn parse(line: &str) -> Option<Self> {
        let mut parts = line.strip_prefix("rules-v1 ")?.split_ascii_whitespace();
        let mut rules = Self::default();
        for slot in &mut rules.0 {
            let step = parts.next()?.parse().ok()?;
            let reset = parts.next()?.parse().ok()?;
            let limit = parts.next()?.parse().ok()?;
            if step == 0 || reset > limit {
                return None;
            }
            *slot = Rule { step, reset, limit };
        }
        parts.next().is_none().then_some(rules)
    }
}
