//! The VM fast paths of the flat ASCII string intrinsics `len`, `byte`, `char` and `rep`. Each
//! declines anything else, which the host function answers.

use super::super::*;
use super::{FIRST_ONE_BASED, resolve_one_based_pos};
use crate::vm::wtf16::Units;

/// `string.byte(s [, i [, j]])` takes at most the string and two bounds.
const BYTE_MAX_ARGS: usize = 3;
/// The argument position of `string.byte`'s `j` bound, after the string and `i`.
const BYTE_END_ARG: usize = 2;
/// The most codes a `string.byte` fast path returns; a longer range is the host's.
const BYTE_FAST_MAX_RESULTS: i64 = 16;
/// The highest ASCII code: the most `string.char` and the fast paths write as one byte.
const ASCII_MAX_CODE: u8 = 0x7F;
/// The longest `string.rep` result the fast path builds; a longer one is the host's.
const REP_FAST_MAX_BYTES: usize = 1 << 16;

impl Vm {
    /// The bytes of `s` when it is flat ASCII text, read by `read`; any other value is `None`.
    fn with_flat_ascii<R>(&self, s: Value, read: impl FnOnce(&[u8]) -> R) -> Option<R> {
        let text = self.heap.flat_text(s)?;
        let Units::Ascii(bytes) = text.units() else {
            return None;
        };
        Some(read(bytes))
    }

    /// `string.len(s)` of flat ASCII text: its byte count.
    pub(super) fn intrinsic_string_len(&mut self, args: &[Value]) -> Option<Value> {
        let [s] = *args else {
            return None;
        };
        let len = self.with_flat_ascii(s, <[u8]>::len)?;
        self.reset_extra_returns_if_set();
        Some(self.exact_int64(len as i64))
    }

    /// `string.byte(s [, i [, j]])` of flat ASCII text: its codes as the call's returns, with the
    /// bounds of Lua's `str_byte` (a default `j` is the raw `i`).
    pub(super) fn intrinsic_string_byte(&mut self, args: &[Value]) -> Option<Value> {
        if !(1..=BYTE_MAX_ARGS).contains(&args.len()) {
            return None;
        }
        let i_raw = self.concat_bound(args.get(1).copied(), FIRST_ONE_BASED)?;
        let j_raw = self.concat_bound(args.get(BYTE_END_ARG).copied(), i_raw)?;
        let codes = self
            .with_flat_ascii(args[0], |bytes| byte_codes(bytes, i_raw, j_raw))
            .flatten()?;
        let values: Vec<Value> = codes.into_iter().map(|code| self.exact_int64(code)).collect();
        Some(self.set_return_values(&values))
    }

    /// `string.char(c ...)` of ASCII codes: their text.
    pub(super) fn intrinsic_string_char(&mut self, args: &[Value]) -> Option<Value> {
        let mut out = Vec::with_capacity(args.len());
        for &arg in args {
            let code = self.value_to_integer(arg)?;
            out.push(u8::try_from(code).ok().filter(|&byte| byte <= ASCII_MAX_CODE)?);
        }
        self.reset_extra_returns_if_set();
        Some(self.heap.alloc_ascii_run(&out))
    }

    /// `string.rep(s, n)` of flat ASCII text, without a separator, to a short result.
    pub(super) fn intrinsic_string_rep(&mut self, args: &[Value]) -> Option<Value> {
        let [s, count] = *args else {
            return None;
        };
        let n = usize::try_from(self.value_to_integer(count)?.max(0))
            .ok()
            .filter(|&n| n <= REP_FAST_MAX_BYTES)?;
        let repeated = self
            .with_flat_ascii(s, |bytes| {
                (bytes.len().checked_mul(n)? <= REP_FAST_MAX_BYTES).then(|| bytes.repeat(n))
            })
            .flatten()?;
        self.reset_extra_returns_if_set();
        Some(self.heap.alloc_ascii_run(&repeated))
    }
}

/// The codes of `bytes` at the one-based positions `i_raw..=j_raw` under Lua's `str_byte` bounds.
/// `None` past `BYTE_FAST_MAX_RESULTS` codes, which the host answers.
fn byte_codes(bytes: &[u8], i_raw: i64, j_raw: i64) -> Option<Vec<i64>> {
    let len = bytes.len() as i64;
    let i = resolve_one_based_pos(i_raw, len).max(FIRST_ONE_BASED);
    let j = resolve_one_based_pos(j_raw, len).min(len).max(0);
    if i > j {
        return Some(Vec::new());
    }
    if j - i >= BYTE_FAST_MAX_RESULTS {
        return None;
    }
    Some(bytes[(i - 1) as usize..j as usize].iter().map(|&b| i64::from(b)).collect())
}
