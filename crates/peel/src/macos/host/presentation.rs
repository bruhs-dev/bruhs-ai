#[derive(Default)]
pub(in crate::macos) struct Presentation {
    requested: bool,
    entering: bool,
    owned: bool,
}

impl Presentation {
    pub(super) fn settled(&mut self, full: bool) {
        self.entering = false;
        self.owned &= full;
    }

    pub(super) fn toggle(&mut self, request: bool, current: bool) -> bool {
        let start = request && !self.requested;
        self.requested = request;
        if self.entering {
            return false;
        }
        if start && !current {
            self.entering = true;
            self.owned = true;
            return true;
        }
        if !request && self.owned {
            self.owned = false;
            return current;
        }
        false
    }
}

#[cfg(test)]
mod tests;
