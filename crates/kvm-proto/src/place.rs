//! Large values built where they are to stay, for statics that would otherwise lie in the image as they start.
//!
//! A static with one byte that isn't zero is stored whole in flash and copied to RAM at boot: the engine took 267 KB of
//! the RP2354B's image that way, 96 % of it zeros. Built at run time and moved, it doesn't fit the stack.
//! [`placed!`](crate::placed) writes such a struct's constant once and makes two functions of it: a `const fn` that
//! returns it, and one that writes it to its place field by field.

/// Writes every element of the array at `p` with `f`.
///
/// # Safety
/// `p` is valid for writes and aligned, and `f` initialises what it is given.
pub unsafe fn each<T, const N: usize>(p: *mut [T; N], f: unsafe fn(*mut T)) {
    for i in 0..N {
        // SAFETY: element `i` of the array at `p`.
        unsafe { f(p.cast::<T>().add(i)) }
    }
}

/// `placed! { impl Type { pub const fn NEW, PLACE; field: value, field: value => place, … } }` makes
/// `pub const fn NEW() -> Type` and `pub unsafe fn PLACE(p: *mut Type)`, which leave the same value. `place` is an
/// `unsafe fn(*mut Field)` (or a closure) for a field that is itself large; the others are written as `value`. Every
/// field has to be listed: the `const fn` is an ordinary struct expression.
#[macro_export]
macro_rules! placed {
    (impl $t:ident {
        $(#[$doc:meta])* $vis:vis const fn $new:ident, $place:ident;
        $($f:ident : $v:expr $(=> $p:expr)?),+ $(,)?
    }) => {
        impl $t {
            $(#[$doc])*
            $vis const fn $new() -> Self {
                Self { $($f: $v),+ }
            }

            #[doc = concat!("Writes [`", stringify!($new), "`](Self::", stringify!($new), ") to `p`, without a copy of")]
            /// it on the stack or in the image.
            ///
            /// # Safety
            /// `p` is valid for writes and aligned. What was there is not dropped.
            $vis unsafe fn $place(p: *mut Self) {
                // SAFETY: the fields of the struct at `p`.
                unsafe { $($crate::placed!(@field &raw mut (*p).$f, $v $(, $p)?);)+ }
            }
        }
    };
    (@field $at:expr, $v:expr) => { $at.write($v) };
    (@field $at:expr, $v:expr, $p:expr) => { ($p)($at) };
}

/// For tests: whether `place` leaves the same bytes as `new`, but for those neither means (padding, and the room of an
/// `Option` that is `None` or of a vector's unused elements).
///
/// Each writes twice, over memory and a stack filled with 0x00 and with 0xFF: a byte that comes out as the fill both times
/// carries nothing, whether it was skipped or copied from a temporary's gap. The others have to be the same. Only for
/// optimised builds, unless T has no gaps: others fill gaps with whatever a register holds.
#[cfg(feature = "place-check")]
pub mod check {
    extern crate std;
    use std::alloc::{Layout, alloc, dealloc, handle_alloc_error};
    use std::vec::Vec;

    const STACK: usize = 16 << 20;
    const PAINTED: usize = 12 << 20;

    #[inline(never)]
    fn paint(fill: u8) {
        let mut a = core::mem::MaybeUninit::<[u8; PAINTED]>::uninit();
        // SAFETY: its own bytes.
        unsafe { core::hint::black_box(a.as_mut_ptr()).write_bytes(fill, 1) };
        core::hint::black_box(&a);
    }

    fn image<T>(fill: u8, write: impl Fn(*mut T) + Send) -> Vec<u8> {
        std::thread::scope(|s| {
            let run = move || {
                let l = Layout::new::<T>();
                // SAFETY: a fresh allocation of T's layout, filled before it is read. The bytes are read volatile
                // through a pointer the compiler knows nothing of: a gap has the fill, or a temporary's.
                unsafe {
                    let p = alloc(l);
                    if p.is_null() {
                        handle_alloc_error(l);
                    }
                    p.write_bytes(fill, l.size());
                    paint(fill);
                    write(core::hint::black_box(p).cast());
                    let v = (0..l.size()).map(|i| core::hint::black_box(p).add(i).read_volatile()).collect();
                    dealloc(p, l);
                    v
                }
            };
            std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, run).unwrap().join().unwrap()
        })
    }

    /// Offsets of bytes that differ, and how many `place` gave a value.
    pub fn differences<T>(new: fn() -> T, place: unsafe fn(*mut T)) -> (Vec<usize>, usize) {
        // SAFETY: `image` gives valid, aligned memory.
        let a = [0u8, 0xFF].map(|f| image::<T>(f, |p| unsafe { p.write(new()) }));
        let b = [0u8, 0xFF].map(|f| image::<T>(f, |p| unsafe { place(p) }));
        let gap = |m: &[Vec<u8>; 2], i: usize| m[0][i] == 0 && m[1][i] == 0xFF;
        let n = a[0].len();
        let differ = (0..n).filter(|&i| !gap(&a, i) && !gap(&b, i) && (a[0][i], a[1][i]) != (b[0][i], b[1][i]));
        (differ.collect(), (0..n).filter(|&i| !gap(&b, i)).count())
    }
}
