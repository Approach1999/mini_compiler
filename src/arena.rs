use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::ops::{Index, IndexMut};

#[repr(transparent)]
pub struct Id<T> {
    raw: u32,
    marker: PhantomData<fn() -> T>,
}

impl<T> Copy for Id<T> {}

impl<T> Clone for Id<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> PartialEq for Id<T> {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl<T> Eq for Id<T> {
    // ...
}

impl<T> Hash for Id<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.raw.hash(state);
    }
}

impl<T> fmt::Debug for Id<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Id").field(&self.raw).finish()
    }
}

impl<T> Id<T> {
    fn new(raw: u32) -> Self {
        Self {
            raw,
            marker: PhantomData,
        }
    }

    pub fn index(self) -> usize {
        self.raw as usize
    }
}

pub struct Arena<T> {
    items: Vec<T>,
}

impl<T> Arena<T> {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            items: Vec::with_capacity(capacity),
        }
    }

    pub fn alloc(&mut self, value: T) -> Id<T> {
        let index = u32::try_from(self.items.len()).expect("Arena index overflow");

        self.items.push(value);

        Id::new(index)
    }

    pub fn get(&self, id: Id<T>) -> Option<&T> {
        self.items.get(id.index())
    }

    pub fn get_mut(&mut self, id: Id<T>) -> Option<&mut T> {
        self.items.get_mut(id.index())
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

impl<T> Index<Id<T>> for Arena<T> {
    type Output = T;

    fn index(&self, id: Id<T>) -> &Self::Output {
        &self.items[id.index()]
    }
}

impl<T> IndexMut<Id<T>> for Arena<T> {
    fn index_mut(&mut self, id: Id<T>) -> &mut Self::Output {
        &mut self.items[id.index()]
    }
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self { items: Vec::new() }
    }
}

impl<T> Arena<T> {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (Id<T>, &T)> + DoubleEndedIterator + '_ {
        self.items
            .iter()
            .enumerate()
            .map(|(index, item)| (Id::new(index as u32), item))
    }

    pub fn iter_mut(
        &mut self,
    ) -> impl ExactSizeIterator<Item = (Id<T>, &mut T)> + DoubleEndedIterator + '_ {
        self.items
            .iter_mut()
            .enumerate()
            .map(|(index, item)| (Id::new(index as u32), item))
    }

    pub fn ids(&self) -> impl ExactSizeIterator<Item = Id<T>> + DoubleEndedIterator + '_ {
        (0..self.items.len()).map(|index| Id::new(index as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_id_copy_without_bounds() {
        // 故意不为 Node 实现任何 trait
        struct Node {
            _name: String,
        }

        let first = Id::<Node>::new(42);
        let second = first;

        // first 仍然可以使用
        assert_eq!(first.index(), 42);
        assert_eq!(second.index(), 42);

        let third = first.clone();
        assert_eq!(third.index(), 42);
    }

    #[test]
    fn test_id_size() {
        assert_eq!(std::mem::size_of::<Id<String>>(), 4);
        assert_eq!(std::mem::size_of::<Id<Vec<u8>>>(), 4);
    }

    #[test]
    fn test_id_equality_without_bounds() {
        struct Node;

        let a = Id::<Node>::new(1);
        let b = Id::<Node>::new(1);
        let c = Id::<Node>::new(2);

        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn test_id_hash_without_bounds() {
        use std::collections::HashSet;

        struct Node;

        let mut ids = HashSet::new();

        assert!(ids.insert(Id::<Node>::new(1)));
        assert!(!ids.insert(Id::<Node>::new(1)));
        assert!(ids.insert(Id::<Node>::new(2)));

        assert_eq!(ids.len(), 2);
    }

    #[test]
    fn test_id_debug_without_bounds() {
        struct Node;

        let id = Id::<Node>::new(42);

        assert_eq!(format!("{id:?}"), "Id(42)");
    }

    #[test]
    fn test_id_send_sync_without_bounds() {
        use std::rc::Rc;

        fn assert_send_sync<T: Send + Sync>() {}

        assert_send_sync::<Id<Rc<i32>>>();
    }

    #[test]
    fn test_arena_new() {
        let arena = Arena::<String>::new();

        assert_eq!(arena.len(), 0);
        assert!(arena.is_empty());
    }

    #[test]
    fn test_arena_with_capacity() {
        let arena = Arena::<String>::with_capacity(16);

        assert!(arena.is_empty());
        assert!(arena.items.capacity() >= 16);
    }

    #[test]
    fn test_arena_alloc() {
        let mut arena = Arena::new();

        let a = arena.alloc(String::from("hello"));
        let b = arena.alloc(String::from("world"));

        assert_eq!(a.index(), 0);
        assert_eq!(b.index(), 1);
        assert_eq!(arena.len(), 2);
        assert!(!arena.is_empty());
    }

    #[test]
    fn test_arena_get() {
        let mut arena = Arena::new();

        let id = arena.alloc(String::from("hello"));

        assert_eq!(arena.get(id).unwrap(), "hello");
    }

    #[test]
    fn test_arena_get_mut() {
        let mut arena = Arena::new();

        let id = arena.alloc(String::from("hello"));

        arena.get_mut(id).unwrap().push_str(" world");

        assert_eq!(arena.get(id).unwrap(), "hello world");
    }

    #[test]
    fn test_arena_invalid_id() {
        let mut arena = Arena::<i32>::new();

        arena.alloc(10);

        let invalid = Id::new(100);

        assert!(arena.get(invalid).is_none());
        assert!(arena.get_mut(invalid).is_none());
    }

    #[test]
    fn test_arena_id_stability() {
        let mut arena = Arena::with_capacity(1);

        let first = arena.alloc(42);

        for i in 0..10_000 {
            arena.alloc(i);
        }

        assert_eq!(arena.len(), 10_001);
        assert_eq!(first.index(), 0);
        assert_eq!(arena.get(first), Some(&42));
    }

    #[test]
    fn test_arena_recursive_nodes() {
        enum Expr {
            Integer(i32),
            Add(Id<Expr>, Id<Expr>),
        }

        let mut arena = Arena::new();

        let a = arena.alloc(Expr::Integer(2));
        let b = arena.alloc(Expr::Integer(3));
        let root = arena.alloc(Expr::Add(a, b));

        match arena.get(root).unwrap() {
            Expr::Add(lhs, rhs) => {
                assert!(matches!(arena.get(*lhs), Some(Expr::Integer(2))));

                assert!(matches!(arena.get(*rhs), Some(Expr::Integer(3))));
            }
            _ => panic!("Expected Add expression"),
        }
    }

    #[test]
    fn test_arena_index() {
        let mut arena = Arena::new();
        let id = arena.alloc(String::from("hello"));

        assert_eq!(&arena[id], "hello");
    }

    #[test]
    fn test_arena_index_mut() {
        let mut arena = Arena::new();
        let id = arena.alloc(String::from("hello"));

        arena[id].push_str(" world");

        assert_eq!(&arena[id], "hello world");
    }

    #[test]
    #[should_panic(expected = "index out of bounds")]
    fn test_arena_index_invalid() {
        let arena = Arena::<i32>::new();

        let _ = arena[Id::new(0)];
    }

    #[test]
    #[should_panic(expected = "index out of bounds")]
    fn test_arena_index_mut_invalid() {
        let mut arena = Arena::<i32>::new();

        arena[Id::new(0)] = 42;
    }

    #[test]
    fn test_arena_default_without_bounds() {
        struct Node;

        let arena = Arena::<Node>::default();

        assert!(arena.is_empty());
    }

    #[test]
    fn test_arena_index_copy_value() {
        let mut arena = Arena::new();
        let id = arena.alloc(42_i32);

        let value = arena[id];

        assert_eq!(value, 42);
        assert_eq!(arena[id], 42);
    }

    #[test]
    fn test_arena_iter() {
        let mut arena = Arena::new();

        let a = arena.alloc(10);
        let b = arena.alloc(20);
        let c = arena.alloc(30);

        let items: Vec<_> = arena.iter().collect();

        assert_eq!(items, vec![(a, &10), (b, &20), (c, &30)]);
    }

    #[test]
    fn test_arena_iter_mut() {
        let mut arena = Arena::new();

        let a = arena.alloc(10);
        let b = arena.alloc(20);

        for (id, value) in arena.iter_mut() {
            *value += id.index() as i32;
        }

        assert_eq!(arena[a], 10);
        assert_eq!(arena[b], 21);
    }

    #[test]
    fn test_arena_ids() {
        let mut arena = Arena::new();

        let a = arena.alloc(10);
        let b = arena.alloc(20);
        let c = arena.alloc(30);

        assert_eq!(arena.ids().collect::<Vec<_>>(), vec![a, b, c]);
    }

    #[test]
    fn test_arena_empty_iterators() {
        let mut arena = Arena::<String>::new();

        assert_eq!(arena.iter().next(), None);
        assert_eq!(arena.iter_mut().next(), None);
        assert_eq!(arena.ids().next(), None);
    }

    #[test]
    fn test_arena_exact_size_iterator() {
        let mut arena = Arena::new();

        arena.alloc(10);
        arena.alloc(20);
        arena.alloc(30);

        let mut iter = arena.iter();

        assert_eq!(iter.len(), 3);

        iter.next();

        assert_eq!(iter.len(), 2);

        iter.next_back();

        assert_eq!(iter.len(), 1);
    }

    #[test]
    fn test_arena_reverse_iterator() {
        let mut arena = Arena::new();

        let a = arena.alloc(10);
        let b = arena.alloc(20);
        let c = arena.alloc(30);

        assert_eq!(
            arena.iter().rev().collect::<Vec<_>>(),
            vec![(c, &30), (b, &20), (a, &10)]
        );

        assert_eq!(arena.ids().rev().collect::<Vec<_>>(), vec![c, b, a]);
    }
}
