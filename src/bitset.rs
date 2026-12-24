use std::iter::FusedIterator;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[must_use]
pub struct BitSet(u128);

impl BitSet {
    pub const CAPACITY: usize = u128::BITS as usize;

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn singleton(index: usize) -> Self {
        assert!(index < Self::CAPACITY, "bit index out of bounds");

        Self(1u128 << index)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, index: usize) -> bool {
        !self.is_disjoint(Self::singleton(index))
    }

    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    // 添加一个元素，返回新集合
    pub const fn with(self, index: usize) -> Self {
        self.union(Self::singleton(index))
    }

    // 移除一个元素，返回新集合
    pub const fn without(self, index: usize) -> Self {
        self.difference(Self::singleton(index))
    }

    // 并集
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    // 交集
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    // 差集
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    // 对称差
    pub const fn symmetric_difference(self, other: Self) -> Self {
        Self(self.0 ^ other.0)
    }

    // 判断是否为子集
    pub const fn is_subset(self, other: Self) -> bool {
        (self.0 & other.0) == self.0
    }

    // 判断两个集合是否不相交
    pub const fn is_disjoint(self, other: Self) -> bool {
        (self.0 & other.0) == 0
    }
}

#[derive(Debug, Clone)]
pub struct BitSetIter {
    remaining: u128,
}

impl Iterator for BitSetIter {
    type Item = usize;

    fn next(&mut self) -> Option<Self::Item> {
        // 1. 如果 remaining 为 0，返回 None
        if self.remaining == 0u128 {
            return None;
        }

        // 2. 找到最低位的 1 的下标
        let index = self.remaining.trailing_zeros();
        // 3. 消除最低位的 1
        self.remaining &= self.remaining - 1u128;
        // 4. 返回下标
        Some(index as usize)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.remaining.count_ones() as usize;

        (len, Some(len))
    }
}

impl IntoIterator for BitSet {
    type Item = usize;
    type IntoIter = BitSetIter;

    fn into_iter(self) -> Self::IntoIter {
        BitSetIter { remaining: self.0 }
    }
}
impl ExactSizeIterator for BitSetIter {}
impl FusedIterator for BitSetIter {}

impl DoubleEndedIterator for BitSetIter {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }

        let index = u128::BITS - 1 - self.remaining.leading_zeros();

        self.remaining ^= 1u128 << index;

        Some(index as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty() {
        let set = BitSet::empty();

        assert!(set.is_empty());
        assert_eq!(set.len(), 0);
    }

    #[test]
    fn test_default() {
        assert_eq!(BitSet::default(), BitSet::empty());
    }

    #[test]
    fn test_singleton() {
        let set = BitSet::singleton(5);

        assert!(set.contains(5));
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn test_all_singleton_positions() {
        for index in 0..BitSet::CAPACITY {
            let set = BitSet::singleton(index);

            assert!(set.contains(index));
            assert_eq!(set.len(), 1);
            assert_eq!(set.into_iter().next(), Some(index));
            assert_eq!(set.into_iter().next_back(), Some(index));
        }
    }

    #[test]
    fn test_boundary_bits() {
        let set = BitSet::empty().with(0).with(127);

        assert!(set.contains(0));
        assert!(set.contains(127));
        assert_eq!(set.len(), 2);
    }

    #[test]
    #[should_panic(expected = "bit index out of bounds")]
    fn test_singleton_out_of_bounds() {
        let _ = BitSet::singleton(128);
    }

    #[test]
    #[should_panic(expected = "bit index out of bounds")]
    fn test_contains_out_of_bounds() {
        BitSet::empty().contains(128);
    }

    #[test]
    #[should_panic(expected = "bit index out of bounds")]
    fn test_with_out_of_bounds() {
        let _ = BitSet::empty().with(128);
    }

    #[test]
    #[should_panic(expected = "bit index out of bounds")]
    fn test_without_out_of_bounds() {
        let _ = BitSet::empty().without(128);
    }

    #[test]
    fn test_with() {
        let set = BitSet::empty().with(1).with(3);

        assert!(set.contains(1));
        assert!(set.contains(3));
        assert!(!set.contains(2));
        assert_eq!(set.len(), 2);
    }

    #[test]
    fn test_with_idempotence() {
        let set = BitSet::singleton(5);

        assert_eq!(set.with(5), set);
        assert_eq!(set.with(5).with(5), set);
    }

    #[test]
    fn test_without() {
        let set = BitSet::empty().with(1).with(3);

        let result = set.without(1);

        assert!(!result.contains(1));
        assert!(result.contains(3));
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn test_without_missing_element() {
        let set = BitSet::singleton(3);

        assert_eq!(set.without(5), set);
    }

    #[test]
    fn test_value_semantics() {
        let a = BitSet::singleton(1);
        let b = a.with(2);

        assert!(!a.contains(2));
        assert!(b.contains(2));
    }

    #[test]
    fn test_union() {
        let a = BitSet::empty().with(1).with(3);
        let b = BitSet::empty().with(3).with(5);

        assert_eq!(a.union(b), BitSet::empty().with(1).with(3).with(5));
    }

    #[test]
    fn test_intersection() {
        let a = BitSet::empty().with(1).with(3);
        let b = BitSet::empty().with(3).with(5);

        assert_eq!(a.intersection(b), BitSet::singleton(3));
    }

    #[test]
    fn test_difference() {
        let a = BitSet::empty().with(1).with(3);
        let b = BitSet::empty().with(3).with(5);

        assert_eq!(a.difference(b), BitSet::singleton(1));
        assert_eq!(b.difference(a), BitSet::singleton(5));
    }

    #[test]
    fn test_symmetric_difference() {
        let a = BitSet::empty().with(1).with(3);
        let b = BitSet::empty().with(3).with(5);

        assert_eq!(a.symmetric_difference(b), BitSet::empty().with(1).with(5));

        assert!(a.symmetric_difference(a).is_empty());
    }

    #[test]
    fn test_subset() {
        let a = BitSet::singleton(1);
        let b = a.with(2);

        assert!(a.is_subset(b));
        assert!(a.is_subset(a));
        assert!(!b.is_subset(a));
        assert!(BitSet::empty().is_subset(a));
    }

    #[test]
    fn test_disjoint() {
        let a = BitSet::singleton(1);
        let b = BitSet::singleton(2);

        assert!(a.is_disjoint(b));
        assert!(!a.is_disjoint(a));
        assert!(a.is_disjoint(BitSet::empty()));
    }

    #[test]
    fn test_algebraic_properties() {
        let a = BitSet::empty().with(1).with(4);
        let b = BitSet::empty().with(2).with(4);
        let c = BitSet::empty().with(3).with(5);

        // 交换律
        assert_eq!(a.union(b), b.union(a));
        assert_eq!(a.intersection(b), b.intersection(a));

        // 结合律
        assert_eq!(a.union(b).union(c), a.union(b.union(c)));

        // 幂等律
        assert_eq!(a.union(a), a);
        assert_eq!(a.intersection(a), a);

        // 分配律
        assert_eq!(
            a.intersection(b.union(c)),
            a.intersection(b).union(a.intersection(c))
        );
    }

    #[test]
    fn test_const_evaluation() {
        const SET: BitSet = BitSet::empty().with(1).with(3).with(5);

        const LEN: usize = SET.len();

        assert_eq!(LEN, 3);
        assert!(SET.contains(3));
    }

    #[test]
    fn test_iterator_empty() {
        let mut iter = BitSet::empty().into_iter();

        assert_eq!(iter.next(), None);
        assert_eq!(iter.next_back(), None);
        assert_eq!(iter.len(), 0);
    }

    #[test]
    fn test_iterator_forward() {
        let set = BitSet::empty().with(100).with(3).with(7);

        let result: Vec<_> = set.into_iter().collect();

        assert_eq!(result, vec![3, 7, 100]);
    }

    #[test]
    fn test_iterator_backward() {
        let set = BitSet::empty().with(100).with(3).with(7);

        let result: Vec<_> = set.into_iter().rev().collect();

        assert_eq!(result, vec![100, 7, 3]);
    }

    #[test]
    fn test_iterator_mixed() {
        let set = BitSet::empty().with(0).with(3).with(5).with(127);

        let mut iter = set.into_iter();

        assert_eq!(iter.next(), Some(0));
        assert_eq!(iter.next_back(), Some(127));
        assert_eq!(iter.next_back(), Some(5));
        assert_eq!(iter.next(), Some(3));

        assert_eq!(iter.next(), None);
        assert_eq!(iter.next_back(), None);
    }

    #[test]
    fn test_iterator_exact_size() {
        let set = BitSet::empty().with(1).with(2).with(3);

        let mut iter = set.into_iter();

        assert_eq!(iter.size_hint(), (3, Some(3)));
        assert_eq!(iter.len(), 3);

        iter.next();
        assert_eq!(iter.len(), 2);

        iter.next_back();
        assert_eq!(iter.len(), 1);

        iter.next();
        assert_eq!(iter.size_hint(), (0, Some(0)));
    }

    #[test]
    fn test_iterator_fused() {
        fn assert_fused<I: std::iter::FusedIterator>(_: &I) {}

        let mut iter = BitSet::singleton(5).into_iter();

        assert_fused(&iter);

        assert_eq!(iter.next(), Some(5));
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next_back(), None);
        assert_eq!(iter.next(), None);
    }

    #[test]
    fn test_full_set() {
        let mut set = BitSet::empty();

        for index in 0..BitSet::CAPACITY {
            set = set.with(index);
        }

        assert_eq!(set.len(), 128);

        assert_eq!(
            set.into_iter().collect::<Vec<_>>(),
            (0..128).collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_independent_iterators() {
        let set = BitSet::empty().with(1).with(3);

        let mut a = set.into_iter();
        let mut b = set.into_iter();

        assert_eq!(a.next(), Some(1));
        assert_eq!(a.next(), Some(3));
        assert_eq!(b.next(), Some(1));

        assert_eq!(set.len(), 2);
    }
}
