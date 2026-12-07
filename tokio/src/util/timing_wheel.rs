use super::linked_list::{Link, LinkedList};
use std::mem;
use std::num::NonZero;
use std::ops;
use std::ptr::NonNull;

const LEVEL_COUNT: usize = 6;
const SLOT_BITS: usize = 6;
const SLOT_COUNT: usize = 1 << SLOT_BITS;

/// Timing wheel.
#[derive(Debug)]
pub(crate) struct TimingWheel<L: Link> {
    elapsed: u64,
    levels: [Level<L>; LEVEL_COUNT],
}

/// Single level timing wheel.
#[derive(Debug)]
struct Level<L: Link> {
    /// Timer slots.
    slots: [LinkedList<L>; SLOT_COUNT],
    /// Bitmap tracking occupied slots.
    ///
    /// Bucket zero is the LSB (little-endian).
    occupied: Occupied,
}

impl<L: Link> TimingWheel<L> {
    fn peek_position(&self) -> Option<(usize, usize)> {
        (0..LEVEL_COUNT).find_map(|level| {
            let min_deadline = self.elapsed + 1;
            let slot = self.levels[level]
                .occupied
                .next_slot(slot_for(min_deadline, level))?;
            Some((level, slot))
        })
    }
    pub(crate) fn peek(&self) -> Option<NonZero<u64>> {
        let (level, slot) = self.peek_position()?;

        let level_range = level_range(level);
        let slot_range = slot_range(level);

        let level_start = self.elapsed - (self.elapsed % level_range);
        let mut deadline = level_start + slot as u64 * slot_range;
        if deadline <= self.elapsed {
            deadline += level_range;
        }

        NonZero::new(deadline)
    }
    pub(crate) fn insert(&mut self, deadline: u64, item: L::Handle) -> Result<(), L::Handle> {
        if deadline <= self.elapsed {
            return Err(item);
        }

        let level = level_for(deadline, self.elapsed);
        let slot = slot_for(deadline, level);
        self.levels[level].insert(slot, item);
        Ok(())
    }
    pub(crate) unsafe fn remove(&mut self, deadline: u64, item: NonNull<L::Target>) {
        let level = level_for(deadline, self.elapsed);
        let slot = slot_for(deadline, level);
        unsafe { self.levels[level].remove(slot, item) };
    }
    pub(crate) fn advance(&mut self, until: u64) -> Advance<'_, L> {
        todo!()
    }
}

impl<L: Link> Level<L> {
    fn insert(&mut self, slot: usize, item: L::Handle) {
        self.slots[slot].push_front(item);
        self.occupied.set(slot, true);
    }
    unsafe fn remove(&mut self, slot: usize, item: NonNull<L::Target>) {
        let val = unsafe { self.slots[slot].remove(item) };
        assert!(
            val.is_some(),
            "Attempt to remove item not present in the timing wheel"
        );

        if self.slots[slot].is_empty() {
            debug_assert!(self.occupied.get(slot));
            self.occupied.set(slot, false);
        }
    }
    fn take(&mut self, slot: usize) -> LinkedList<L> {
        self.occupied.set(slot, false);

        mem::take(&mut self.slots[slot])
    }
}

impl<L: Link> Default for TimingWheel<L> {
    fn default() -> Self {
        Self {
            elapsed: 0,
            levels: Default::default(),
        }
    }
}
impl<L: Link> Default for Level<L> {
    fn default() -> Self {
        Self {
            slots: [const { LinkedList::new() }; SLOT_COUNT],
            occupied: Occupied::default(),
        }
    }
}

pub(crate) struct Advance<'a, L: Link> {
    until: u64,
    wheel: &'a mut TimingWheel<L>,
}

impl<L: Link> Iterator for Advance<'_, L> {
    type Item = L::Handle;

    fn next(&mut self) -> Option<Self::Item> {
        let Some((level, slot)) = self.wheel.peek_position() else {
            self.wheel.elapsed = self.until;
            return None;
        };

        let level_range = level_range(level);
        let slot_range = slot_range(level);

        let level_start = self.wheel.elapsed - (self.wheel.elapsed % level_range);
        let mut deadline = level_start + slot as u64 * slot_range;
        if deadline <= self.wheel.elapsed {
            deadline += level_range;
        }

        if self.until < deadline {
            self.wheel.elapsed = self.until;
            return None;
        }

        None
    }
}

#[derive(Debug, Default)]
struct Occupied(u64);

impl Occupied {
    const fn next_slot(&self, from: usize) -> Option<usize> {
        if self.0 == 0 {
            return None;
        }
        let relative = self.0.rotate_right(from as u32);
        Some((relative.trailing_zeros() as usize + from) % SLOT_COUNT)
    }
    const fn get(&self, slot: usize) -> bool {
        self.0 & 1 << slot != 0
    }
    const fn set(&mut self, slot: usize, value: bool) {
        self.0 &= !(1 << slot);
        self.0 |= (value as u64) << slot;
    }
}

const fn level_range(level: usize) -> u64 {
    1 << (level + 1) * SLOT_BITS
}
const fn slot_range(level: usize) -> u64 {
    1 << level * SLOT_BITS
}

const fn level_for(deadline: u64, elapsed: u64) -> usize {
    const DURATION_MAX: u64 = 1 << SLOT_BITS * LEVEL_COUNT;
    const SLOT_MASK: u64 = SLOT_COUNT as u64 - 1;

    match deadline - 1 ^ elapsed {
        DURATION_MAX.. => LEVEL_COUNT - 1,
        duration => (duration | SLOT_MASK).ilog2() as usize / SLOT_BITS,
    }
}
#[unsafe(no_mangle)]
const fn slot_for(deadline: u64, level: usize) -> usize {
    (deadline - 1 >> level * SLOT_BITS) as usize % SLOT_COUNT
}
#[unsafe(no_mangle)]
const fn slot_for2(deadline: u64, level: usize) -> usize {
    ((deadline - 1 >> level * SLOT_BITS) as usize % SLOT_COUNT).saturating_sub(1)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn level() {
        for i in 1..65 {
            assert_eq!(level_for(i, 0), 0);
        }
    }

    #[test]
    fn slot() {
        assert_eq!(slot_for(65, 1), 0);
    }
}
