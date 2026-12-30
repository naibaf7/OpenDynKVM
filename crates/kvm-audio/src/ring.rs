//! A ring of stereo samples between one writer and one reader, which may be on different cores or in an interrupt.

use core::sync::atomic::{AtomicU32, Ordering};

use crate::Frame;

/// Room for `N` frames (a power of two). One side calls [`Ring::push`], the other the rest.
pub struct Ring<const N: usize> {
    data: [AtomicU32; N],
    /// Frames ever written and read, wrapping.
    head: AtomicU32,
    tail: AtomicU32,
}

fn pack(f: Frame) -> u32 {
    f[0] as u16 as u32 | (f[1] as u16 as u32) << 16
}

fn unpack(v: u32) -> Frame {
    [v as u16 as i16, (v >> 16) as u16 as i16]
}

impl<const N: usize> Default for Ring<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Ring<N> {
    pub const fn new() -> Self {
        assert!(N.is_power_of_two());
        Self { data: [const { AtomicU32::new(0) }; N], head: AtomicU32::new(0), tail: AtomicU32::new(0) }
    }

    /// Frames waiting.
    pub fn len(&self) -> usize {
        self.head.load(Ordering::Acquire).wrapping_sub(self.tail.load(Ordering::Acquire)) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Writer: appends what fits and returns how many that were; the rest is dropped.
    pub fn push(&self, frames: impl IntoIterator<Item = Frame>) -> usize {
        let head = self.head.load(Ordering::Relaxed);
        let free = N - head.wrapping_sub(self.tail.load(Ordering::Acquire)) as usize;
        let mut n = 0;
        for f in frames.into_iter().take(free) {
            self.data[head.wrapping_add(n) as usize % N].store(pack(f), Ordering::Relaxed);
            n += 1;
        }
        self.head.store(head.wrapping_add(n), Ordering::Release);
        n as usize
    }

    /// Reader: the oldest frame.
    #[inline(always)]
    pub fn pop(&self) -> Option<Frame> {
        let tail = self.tail.load(Ordering::Relaxed);
        if self.head.load(Ordering::Acquire) == tail {
            return None;
        }
        let f = unpack(self.data[tail as usize % N].load(Ordering::Relaxed));
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        Some(f)
    }

    /// Reader: drops everything but the newest `keep` frames.
    pub fn skip_to(&self, keep: usize) {
        let drop = self.len().saturating_sub(keep) as u32;
        self.tail.store(self.tail.load(Ordering::Relaxed).wrapping_add(drop), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_limit_and_wrap() {
        let r = Ring::<8>::new();
        for round in 0..100i16 {
            assert_eq!(r.push((0..5).map(|i| [round, -i])), 5);
            assert_eq!(r.push((5..10).map(|i| [round, -i])), 3, "only 8 fit");
            assert_eq!(r.len(), 8);
            for i in 0..8 {
                assert_eq!(r.pop(), Some([round, -i]));
            }
            assert_eq!(r.pop(), None);
        }
        r.push((0..8).map(|i| [i, i]));
        r.skip_to(2);
        assert_eq!((r.pop(), r.pop(), r.pop()), (Some([6, 6]), Some([7, 7]), None));
    }

    #[test]
    fn across_threads() {
        let r = Ring::<64>::new();
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut i = 0u16;
                while i < 20_000 {
                    if r.push([[i as i16, !i as i16]]) == 1 {
                        i += 1;
                    }
                }
            });
            let mut want = 0u16;
            while want < 20_000 {
                if let Some(f) = r.pop() {
                    assert_eq!(f, [want as i16, !want as i16]);
                    want += 1;
                }
            }
        });
    }
}
