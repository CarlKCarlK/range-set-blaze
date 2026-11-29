//! Runs the shared baseline insertion algorithm on `RangeSetBlaze`'s own
//! collections: a `BTreeMap` of ranges and a `Vec` of deletion keys. Neither
//! can fail, so both use `Infallible` and the error paths compile away.

use alloc::{collections::BTreeMap, vec::Vec};
use core::{convert::Infallible, ops::RangeInclusive};

use super::range_insert_algorithm::{DeletionKeys, OrderedMap, internal_add_baseline};
use crate::Integer;

pub(super) fn insert<T: Integer>(
    btree_map: &mut BTreeMap<T, T>,
    len: &mut T::SafeLen,
    range: RangeInclusive<T>,
) {
    // `Vec::new` is a function item, so the factory is statically dispatched
    // and allocates nothing until the first deletion key is pushed.
    let Ok(()) = internal_add_baseline(btree_map, len, range, Vec::new);
}

impl<T: Integer> OrderedMap<T> for BTreeMap<T, T> {
    type Error = Infallible;

    fn predecessor_mut(&mut self, key: T) -> Option<(&T, &mut T)> {
        self.range_mut(..=key).next_back()
    }

    fn suffix_mut<'map>(&'map mut self, key: T) -> impl Iterator<Item = (&'map T, &'map mut T)>
    where
        T: 'map,
    {
        self.range_mut(key..)
    }

    #[inline]
    fn require_selected<'map>(entry: Option<(&'map T, &'map mut T)>) -> (&'map T, &'map mut T) {
        entry.expect("Real assert: there will always be a next")
    }

    fn insert_new(&mut self, start: T, end: T) -> Result<(), Self::Error> {
        let was_there = self.insert(start, end);
        debug_assert!(was_there.is_none()); // real assert
        Ok(())
    }

    fn remove(&mut self, key: &T) {
        self.remove(key);
    }
}

impl<T> DeletionKeys<T> for Vec<T> {
    type Error = Infallible;

    #[inline]
    fn push(&mut self, key: T) -> Result<(), Self::Error> {
        self.push(key);
        Ok(())
    }

    fn is_empty(&self) -> bool {
        // The inherent method, which takes precedence over this trait method.
        Self::is_empty(self)
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use core::iter::Peekable;

    use super::insert;

    // Moved from riscfree's host test of its extracted algorithm.
    #[test]
    fn all_subsets_and_insertions_in_a_small_domain() {
        const WIDTH: u32 = 8;
        for original in 0u32..1 << WIDTH {
            for start in 0..WIDTH {
                for end in 0..WIDTH {
                    let mut btree_map =
                        ranges((0..WIDTH).filter(|point| original & (1 << point) != 0));
                    let mut len = u64::from(original.count_ones());
                    insert(&mut btree_map, &mut len, start..=end);
                    let expected_points = (0..WIDTH).filter(|point| {
                        original & (1 << point) != 0 || (start..=end).contains(point)
                    });
                    assert_eq!(len, expected_points.clone().count() as u64);
                    assert_eq!(btree_map, ranges(expected_points));
                }
            }
        }
    }

    #[test]
    fn full_domain_and_endpoint_extremes() {
        let mut btree_map = BTreeMap::from([(0, 0), (u32::MAX, u32::MAX)]);
        let mut len = 2;
        insert(&mut btree_map, &mut len, 1..=u32::MAX);
        insert(&mut btree_map, &mut len, u32::MAX..=u32::MAX);
        assert_eq!(btree_map, BTreeMap::from([(0, u32::MAX)]));
        assert_eq!(len, 1u64 << 32);
    }

    fn ranges(points: impl Iterator<Item = u32>) -> BTreeMap<u32, u32> {
        let mut points: Peekable<_> = points.peekable();
        let mut btree_map = BTreeMap::new();
        while let Some(start) = points.next() {
            let mut end = start;
            while let Some(&next) = points.peek() {
                if end.checked_add(1) != Some(next) {
                    break;
                }
                end = next;
                points.next();
            }
            btree_map.insert(start, end);
        }
        btree_map
    }
}
