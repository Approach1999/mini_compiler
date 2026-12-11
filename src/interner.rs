use crate::arena::{Arena, Id};
use std::collections::HashMap;
use std::rc::Rc;

pub type NameId = Id<Rc<str>>;

pub struct StringInterner {
    strings: Arena<Rc<str>>,
    ids: HashMap<Rc<str>, NameId>,
}

impl StringInterner {
    pub fn new() -> Self {
        Self {
            strings: Arena::new(),
            ids: HashMap::new(),
        }
    }

    pub fn intern(&mut self, name: &str) -> NameId {
        if let Some(id) = self.get(name) {
            return id;
        }

        let name: Rc<str> = Rc::from(name);

        let id = self.strings.alloc(Rc::clone(&name));

        self.ids.insert(name, id);

        id
    }

    pub fn resolve(&self, id: NameId) -> &str {
        &self.strings[id]
    }

    pub fn get(&self, name: &str) -> Option<NameId> {
        self.ids.get(name).copied()
    }

    pub fn len(&self) -> usize {
        self.strings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }
}

impl Default for StringInterner {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_interner_new() {
        let interner = StringInterner::new();

        assert!(interner.is_empty());
        assert_eq!(interner.len(), 0);
    }

    #[test]
    fn test_intern_same_name() {
        let mut interner = StringInterner::new();

        let a = interner.intern("factorial");
        let b = interner.intern("factorial");

        assert_eq!(a, b);
        assert_eq!(interner.len(), 1);
    }

    #[test]
    fn test_intern_different_names() {
        let mut interner = StringInterner::new();

        let a = interner.intern("main");
        let b = interner.intern("factorial");

        assert_ne!(a, b);
        assert_eq!(interner.len(), 2);
    }

    #[test]
    fn test_interner_resolve() {
        let mut interner = StringInterner::new();

        let id = interner.intern("result");

        assert_eq!(interner.resolve(id), "result");
    }

    #[test]
    fn test_interner_get() {
        let mut interner = StringInterner::new();

        assert_eq!(interner.get("main"), None);
        assert!(interner.is_empty());

        let id = interner.intern("main");

        assert_eq!(interner.get("main"), Some(id));
        assert_eq!(interner.get("unknown"), None);
        assert_eq!(interner.len(), 1);
    }

    #[test]
    fn test_interner_shared_allocation() {
        let mut interner = StringInterner::new();

        let id = interner.intern("factorial");

        let arena_rc = &interner.strings[id];

        let (map_rc, _) = interner.ids.get_key_value("factorial").unwrap();

        assert!(Rc::ptr_eq(arena_rc, map_rc));
        assert_eq!(Rc::strong_count(arena_rc), 2);
    }

    #[test]
    fn test_interner_id_stability() {
        let mut interner = StringInterner::new();

        let first = interner.intern("main");

        for i in 0..10_000 {
            interner.intern(&format!("variable_{i}"));
        }

        assert_eq!(interner.resolve(first), "main");
        assert_eq!(interner.intern("main"), first);
        assert_eq!(interner.len(), 10_001);
    }

    #[test]
    fn test_interner_unicode() {
        let mut interner = StringInterner::new();

        let id = interner.intern("你好");

        assert_eq!(interner.resolve(id), "你好");
        assert_eq!(interner.intern("你好"), id);
    }

    #[test]
    fn test_interner_default() {
        let interner = StringInterner::default();

        assert!(interner.is_empty());
    }

    #[test]
    #[should_panic(expected = "index out of bounds")]
    fn test_interner_invalid_id() {
        let mut another = StringInterner::new();
        let id = another.intern("main");

        let interner = StringInterner::new();

        interner.resolve(id);
    }
}
