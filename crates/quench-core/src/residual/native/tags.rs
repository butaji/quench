//! The inline paths of `int?` and `list?`: the word's tag decides them, with the word layout's
//! constants (`repr::word`). A heap object whose answer needs its table (a tuple that may be a
//! closure's data; a big integer or a symbol) takes the row, which defines the semantics.

use cranelift_codegen::ir::{BlockArg, InstBuilder, Value, condcodes::IntCC, types};

use super::emit::Emit;
use crate::repr::word::{TAG_I32, TAG_MASK, TAG_NIL, TAG_OBJECT, TAG_PREFIX, TAG_REF, TAG_SHIFT};

impl Emit<'_, '_> {
    /// Whether `x` has the tagged prefix (is not a double).
    fn prefixed(&mut self, x: Value) -> Value {
        let prefix = self.konst(TAG_PREFIX);
        let masked = self.fb.ins().band(x, prefix);
        self.fb.ins().icmp(IntCC::Equal, masked, prefix)
    }

    /// The tag field of `x` (meaningful for a prefixed word): `(x >> TAG_SHIFT) & TAG_MASK`.
    fn tag(&mut self, x: Value) -> Value {
        let shift = self.konst(u64::from(TAG_SHIFT));
        let shifted = self.fb.ins().ushr(x, shift);
        let mask = self.konst(TAG_MASK);
        self.fb.ins().band(shifted, mask)
    }

    fn tag_is(&mut self, tag: Value, want: u64) -> Value {
        let w = self.konst(want);
        self.fb.ins().icmp(IntCC::Equal, tag, w)
    }

    /// `int?` of `x`: an integer word (tag `TAG_INT` or `TAG_I32`) is true, a double and the other
    /// tags are false; a heap object takes the row.
    pub fn is_int(&mut self, word: u64, x: Value) -> Value {
        let prefixed = self.prefixed(x);
        let tag = self.tag(x);
        let object = self.tag_is(tag, TAG_OBJECT);
        let unusual = self.fb.ins().band(prefixed, object);
        self.inline_or_row(unusual, word, x, |em| {
            let limit = em.konst(TAG_I32);
            let small = em.fb.ins().icmp(IntCC::UnsignedLessThanOrEqual, tag, limit);
            let test = em.fb.ins().band(prefixed, small);
            em.truth_word(test)
        })
    }

    /// `list?` of `x`: nil is a list, a double and the non-tuple tags are not; a tuple takes the row
    /// (a tuple holding the closure or prim data is a function, not a list).
    pub fn is_list(&mut self, word: u64, x: Value) -> Value {
        let prefixed = self.prefixed(x);
        let tag = self.tag(x);
        let tuple = self.tag_is(tag, TAG_REF);
        let unusual = self.fb.ins().band(prefixed, tuple);
        self.inline_or_row(unusual, word, x, |em| {
            let nil = em.tag_is(tag, TAG_NIL);
            let test = em.fb.ins().band(prefixed, nil);
            em.truth_word(test)
        })
    }

    /// Branches on `unusual`: the row on `x`, or else the inline value `inline` computes. Joins
    /// the two words.
    fn inline_or_row(&mut self, unusual: Value, word: u64, x: Value, inline: impl FnOnce(&mut Self) -> Value) -> Value {
        let join = self.fb.create_block();
        self.fb.append_block_param(join, types::I64);
        let (row, ok) = (self.fb.create_block(), self.fb.create_block());
        self.fb.ins().brif(unusual, row, &[], ok, &[]);
        self.fb.switch_to_block(ok);
        let v = inline(self);
        self.fb.ins().jump(join, &[BlockArg::Value(v)]);
        self.fb.switch_to_block(row);
        let r = self.row_value(word, &[x]);
        self.fb.ins().jump(join, &[BlockArg::Value(r)]);
        self.fb.switch_to_block(join);
        self.fb.block_params(join)[0]
    }
}
