#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn empty(position: usize) -> Self {
        Self {
            start: position,
            end: position,
        }
    }

    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }
}
