#[derive(Default)]
pub(super) struct Keys {
    next: u64,
    pub values: Vec<u64>,
}
impl Keys {
    pub fn extend(&mut self, len: usize) {
        while self.values.len() < len {
            self.values.push(self.next);
            self.next += 1;
        }
        debug_assert_eq!(self.values.len(), len);
    }
    pub fn index(&self, id: u64) -> Option<usize> {
        self.values.binary_search(&id).ok()
    }
}
