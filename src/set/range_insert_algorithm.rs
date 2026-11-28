// The baseline `RangeSetBlaze` insertion algorithm, generic over its map and
// deletion-key collections.
//
// This file is the single source of the algorithm for two backends:
//
// - `RangeSetBlaze` compiles it with `BTreeMap`, `Vec`, and `Infallible` (see
//   `range_insert_adapter.rs`).
// - riscfree (https://github.com/CarlKCarlK/riscfree) compiles this exact file,
//   from a pinned revision of this repository, with a bounded sorted map and
//   caller-provided scratch storage. It proves the resulting linked RISC-V
//   machine code correct, including its out-of-memory returns.
//
// Changing this file changes riscfree's verified machine code when riscfree
// next updates its pin. Keep it free of `RangeSetBlaze`-specific types: it may
// use only `core` and `crate::Integer`. Keep it compatible with `include!`
// (no inner attributes or inner doc comments).

use core::{cmp::max, ops::RangeInclusive};

use crate::Integer;

/// The map operations that insertion needs. Each key is a range start, and
/// its value is the range's inclusive end.
pub(super) trait OrderedMap<T: Integer> {
    /// The error returned when the map cannot allocate.
    type Error;

    /// Returns the entry with the greatest key at or below `key`.
    fn predecessor_mut(&mut self, key: T) -> Option<(&T, &mut T)>;

    /// Lazily yields the entries with keys at or above `key`, in ascending
    /// order. The first yielded value stays borrowable during traversal.
    fn suffix_mut<'map>(&'map mut self, key: T) -> impl Iterator<Item = (&'map T, &'map mut T)>
    where
        T: 'map;

    /// Unwraps the selected entry, which the algorithm has just inserted or
    /// extended. Its absence is an invariant violation; each backend chooses
    /// how to fail.
    fn require_selected<'map>(entry: Option<(&'map T, &'map mut T)>) -> (&'map T, &'map mut T);

    /// Inserts an entry whose key is absent.
    ///
    /// # Errors
    ///
    /// Returns `Self::Error` if the map cannot allocate.
    fn insert_new(&mut self, start: T, end: T) -> Result<(), Self::Error>;

    /// Removes the entry whose key is `key`, which must be present.
    fn remove(&mut self, key: &T);
}

/// A collection of range starts to remove after the successor scan.
pub(super) trait DeletionKeys<T>: IntoIterator<Item = T> {
    /// The error returned when the collection cannot allocate.
    type Error;

    /// Appends a key.
    ///
    /// # Errors
    ///
    /// Returns `Self::Error` if the collection cannot allocate.
    fn push(&mut self, key: T) -> Result<(), Self::Error>;

    fn is_empty(&self) -> bool;
}

/// Inserts `range` into `map` and updates its cached cardinality, `length`.
///
/// `make_deletion_keys` creates an empty deletion-key collection. It runs at
/// most once, and only when the insertion must scan successors. Empty ranges,
/// contained ranges, and failed map insertions never call it.
///
/// # Errors
///
/// Returns an error if either collection cannot allocate. The caller must
/// then discard the set and its cached cardinality.
#[inline]
pub(super) fn internal_add_baseline<T: Integer, Error, Keys: DeletionKeys<T, Error = Error>>(
    map: &mut impl OrderedMap<T, Error = Error>,
    length: &mut T::SafeLen,
    range: RangeInclusive<T>,
    make_deletion_keys: impl FnOnce() -> Keys,
) -> Result<(), Error> {
    let (start, end) = range.into_inner();
    if end < start {
        return Ok(());
    }
    // FUTURE: would be nice of BTreeMap to have a partition_point function that returns two iterators
    if let Some((start_before, end_before)) = map.predecessor_mut(start) {
        // Must check this in two parts to avoid overflow
        if end_before
            .checked_add_one()
            .is_some_and(|end_before_succ| end_before_succ < start)
        {
            internal_add2(map, length, start, end, make_deletion_keys)?;
        } else if *end_before < end {
            *length += T::safe_len(&(*end_before..=end.sub_one()));
            *end_before = end;
            let start_before = *start_before;
            delete_extra(map, length, start_before, end, make_deletion_keys)?;
        } else {
            // completely contained, so do nothing
        }
    } else {
        internal_add2(map, length, start, end, make_deletion_keys)?;
    }
    Ok(())
}

#[inline]
fn internal_add2<T: Integer, Error, Keys: DeletionKeys<T, Error = Error>>(
    map: &mut impl OrderedMap<T, Error = Error>,
    length: &mut T::SafeLen,
    start: T,
    end: T,
    make_deletion_keys: impl FnOnce() -> Keys,
) -> Result<(), Error> {
    map.insert_new(start, end)?;
    delete_extra(map, length, start, end, make_deletion_keys)?;
    *length += T::safe_len(&(start..=end));
    Ok(())
}

fn delete_extra<
    T: Integer,
    Error,
    Backend: OrderedMap<T, Error = Error>,
    Keys: DeletionKeys<T, Error = Error>,
>(
    map: &mut Backend,
    length: &mut T::SafeLen,
    start: T,
    end: T,
    make_deletion_keys: impl FnOnce() -> Keys,
) -> Result<(), Error> {
    let mut after = map.suffix_mut(start);
    let (start_after, end_after) = Backend::require_selected(after.next());
    debug_assert!(start == *start_after && end == *end_after);

    let mut deletion_keys = make_deletion_keys();
    // Stale keys would make the deletion pass remove unrelated ranges.
    debug_assert!(deletion_keys.is_empty());
    let mut end_new = end;
    // Stop at the first gap. Account for each absorbed range before recording
    // its key, and stop at the first failed push.
    for (start_delete, end_delete) in after {
        // must check this in two parts to avoid overflow
        if *start_delete <= end || *start_delete <= end.add_one() {
            end_new = max(end_new, *end_delete);
            *length -= T::safe_len(&(*start_delete..=*end_delete));
            deletion_keys.push(*start_delete)?;
        } else {
            break;
        }
    }
    if end_new > end {
        *length += T::safe_len(&(end..=end_new.sub_one()));
        *end_after = end_new;
    }
    for start in deletion_keys {
        map.remove(&start);
    }
    Ok(())
}
