//! A read proof covers the entire prefix. A write proof covers that
//! same prefix or nothing. Keep both permissions in one length word.
// The backing length and the signed index used by span_access both fit below the sign bit.
const _: () = assert!(!crate::heap::LEN_FLAGS_MASK <= i32::MAX as u32);

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub(super) struct Bound(u32);

impl Bound {
    // A positive signed word admits writes. A nonzero length admits reads.
    const READ_ONLY: u32 = i32::MIN as u32;
    const LENGTH: u32 = !Self::READ_ONLY;
    pub(super) const EMPTY: Self = Self(0);
    pub(super) const DECLINED: Self = Self(Self::READ_ONLY);

    pub(super) fn new(length: usize, writable: bool) -> Self {
        debug_assert!(length <= Self::LENGTH as usize);
        if length == 0 {
            return Self::EMPTY;
        }
        let permission = if writable { 0 } else { Self::READ_ONLY };
        Self(length as u32 | permission)
    }

    #[inline]
    pub(super) fn admits(self, writable: bool) -> bool {
        if writable {
            (self.0 as i32) > 0
        } else {
            self.length() != 0
        }
    }

    #[inline]
    pub(super) fn length(self) -> usize {
        (self.0 & Self::LENGTH) as usize
    }
}

#[test]
fn only_populated_bounds_admit_access() {
    for bound in [Bound::EMPTY, Bound::DECLINED] {
        assert!(!bound.admits(false));
        assert!(!bound.admits(true));
    }
    for length in [0, 1, Bound::LENGTH as usize] {
        for writable in [false, true] {
            let bound = Bound::new(length, writable);
            assert!(bound != Bound::DECLINED);
            assert_eq!(bound.admits(false), length != 0);
            assert_eq!(bound.admits(true), length != 0 && writable);
            assert_eq!(bound.length(), length);
        }
    }
}
