use crate::interner::StringInterner;

#[derive(Default)]
pub struct CompilationSession {
    interner: StringInterner,
}

impl CompilationSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn interner(&self) -> &StringInterner {
        &self.interner
    }

    pub fn interner_mut(&mut self) -> &mut StringInterner {
        &mut self.interner
    }
}
