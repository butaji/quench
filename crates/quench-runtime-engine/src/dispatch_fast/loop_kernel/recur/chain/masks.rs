//! The mask pass of a mask chain (`& | ^` links, `run_masks`): each link folded into the chunk's
//! and and xor masks, column by column.
use super::*;

impl Chain {
    /// One link of a mask chain folded into the chunk's masks: each iteration's `v -> (v & and) ^ xor`
    /// composed with the link's, the link's operand as `words` unless it is a broadcast.
    pub(super) fn mask_link(
        &self,
        link: &Link,
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
        iotas: Iotas,
        and: &mut [i32],
        xor: &mut [i32],
        words: &mut [i32],
    ) {
        let Code::Bits { op, .. } = link.code else {
            unreachable!("a mask chain's links are bitwise")
        };
        let broadcast = self
            .broadcasts
            .iter()
            .find(|&&(_, offset)| offset == link.operand)
            .map(|&(slot, _)| int32_word(scalars[usize::from(slot)]));
        if broadcast.is_none() {
            self.fusion.eval(
                Arg::Col((link.operand as usize / CHUNK) as u16),
                scalars,
                scratch,
                len,
                iotas,
                words,
            );
        }
        fold_masks(op, broadcast, and, xor, words);
    }
}

/// Folds a bitwise link `op` into the chunk's masks, its operand the broadcast `x` or else each
/// word of `words`.
fn fold_masks(
    op: NumberBitwise,
    broadcast: Option<i32>,
    and: &mut [i32],
    xor: &mut [i32],
    words: &[i32],
) {
    macro_rules! fold {
        (|$x:ident, $a:ident, $b:ident| $body:expr) => {
            match broadcast {
                Some($x) => and
                    .iter_mut()
                    .zip(xor.iter_mut())
                    .for_each(|($a, $b)| $body),
                None => and
                    .iter_mut()
                    .zip(xor.iter_mut())
                    .zip(words.iter())
                    .for_each(|(($a, $b), &$x)| $body),
            }
        };
    }
    match op {
        NumberBitwise::And => fold!(|x, a, b| {
            *a &= x;
            *b &= x;
        }),
        NumberBitwise::Or => fold!(|x, a, b| {
            *a &= !x;
            *b |= x;
        }),
        NumberBitwise::Xor => fold!(|x, _a, b| {
            *b ^= x;
        }),
        _ => unreachable!("a mask chain's links are & | ^"),
    }
}
