//! Trait implementations of `JsBigInt`: ownership, equality, ordering, hashing, formatting
//! and conversions from host numbers.

use super::*;

impl Drop for JsBigInt {
    fn drop(&mut self) {
        let len = self.len as usize;
        if Self::spills(len) {
            // SAFETY: `from_digits` made this pointer from a boxed slice of `len` digits.
            drop(unsafe {
                Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                    self.storage.spilled.as_ptr(),
                    len,
                ))
            });
        }
    }
}

impl Clone for JsBigInt {
    fn clone(&self) -> Self {
        if Self::spills(self.len as usize) {
            Self::from_digits(self.negative, self.digits())
        } else {
            // SAFETY: an unspilled value's storage is plain digits.
            Self {
                len: self.len,
                negative: self.negative,
                storage: Storage {
                    inline: unsafe { self.storage.inline },
                },
            }
        }
    }
}

impl PartialEq for JsBigInt {
    fn eq(&self, other: &Self) -> bool {
        self.negative == other.negative && self.digits() == other.digits()
    }
}

impl Eq for JsBigInt {}

impl Ord for JsBigInt {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.negative, other.negative) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => digits::cmp(self.digits(), other.digits()),
            (true, true) => digits::cmp(other.digits(), self.digits()),
        }
    }
}

impl PartialOrd for JsBigInt {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl std::hash::Hash for JsBigInt {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.negative.hash(state);
        self.digits().hash(state);
    }
}

impl std::fmt::Display for JsBigInt {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.to_str_radix(10))
    }
}

impl std::fmt::Debug for JsBigInt {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{self}n")
    }
}

impl From<&num_bigint::BigInt> for JsBigInt {
    fn from(value: &num_bigint::BigInt) -> Self {
        Self::from_digits(
            value.sign() == num_bigint::Sign::Minus,
            &value.magnitude().to_u64_digits(),
        )
    }
}

impl From<u8> for JsBigInt {
    fn from(value: u8) -> Self {
        Self::from_digits(false, &[Digit::from(value)])
    }
}
