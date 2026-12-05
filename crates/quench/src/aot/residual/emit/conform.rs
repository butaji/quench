//! Conforming a held value to the kind that holds it: `undefined` and `null` as the absent word of
//! an optional kind, a boolean as its byte, a string as its text, and a closure as its set's word.
use super::*;

impl Emitter<'_, '_> {
    /// `held`, of kind `have`, as kind `want` holds it: a closure or `null` that a closure set joins is the set's
    /// word, its record address (0 for none) tagged with its function's (`Val::Closures`); any other as it is.
    pub(in crate::aot::residual) fn conform(
        &mut self,
        held: Held,
        have: &Val,
        want: &Val,
    ) -> Result<Held, String> {
        if let Some(absent) = self.conform_absent(held, have, want) {
            return Ok(absent);
        }
        // A boolean the build knows, joined with others, is its byte.
        if let (Val::Bool(value), Val::Boolean) = (have, want) {
            return Ok(Held::Boolean(code::constant(
                self.b,
                types::I8,
                i64::from(*value),
            )));
        }
        // A string joined with others is its string value.
        if *want == Val::Str && have.string() {
            return super::super::print::string(self, held, have).map(Held::Pointer);
        }
        if !matches!(want, Val::Closures(..)) {
            return Ok(held);
        }
        self.conform_closures(held, have)
    }

    /// `undefined` or `null` as a kind that holds it absent: `undefined` an object kind joins is its word
    /// (`register_emit::UNDEFINED_WORD`, `Val::Nullish`); one an int32 kind joins is its absent word (`Val::Optional`),
    /// a Number kind's NaN. `None` for any other value.
    fn conform_absent(&mut self, held: Held, have: &Val, want: &Val) -> Option<Held> {
        if *have == Val::Undefined && want.objects_or_undefined() {
            let word = super::super::register_emit::UNDEFINED_WORD;
            return Some(Held::Pointer(code::constant(
                self.b,
                self.module.pointer,
                word,
            )));
        }
        match want {
            Val::Optional(..) if absent(have) => Some(Held::Number(
                self.absent_optional(held, have),
                kinds::RANK_OPTIONAL,
            )),
            Val::NumberOptional(_) if absent(have) => {
                Some(Held::Number(self.absent_number(held, have), RANK_NUMBER))
            }
            // `undefined`, like `null`, is a closure set's absent member, its word 0: a set that may be absent is
            // called only where a test has cleared it (`Val::closures`), and a strict equality declines
            // (`heap::pointer_comparison`).
            Val::Closures(_, true) if *have == Val::Undefined => Some(Held::Pointer(
                code::constant(self.b, self.module.pointer, 0),
            )),
            _ => None,
        }
    }

    /// `held`, of kind `have`, as a closure set holds it: its record address tagged with its function's, or the set's
    /// word where `have` is a set already (`Val::Closures`).
    fn conform_closures(&mut self, held: Held, have: &Val) -> Result<Held, String> {
        let pointer = self.module.pointer;
        Ok(match (have, held) {
            (Val::Closures(..) | Val::Nullish(None), held) => held,
            (Val::Null | Val::Unset, _) => Held::Pointer(code::constant(self.b, pointer, 0)),
            (Val::Closure(function), _) => {
                let tag = self.module.analysis.closure_tag(*function)?;
                Held::Pointer(code::constant(self.b, pointer, tag))
            }
            (Val::Bound(function), Held::Pointer(record)) => {
                let tag = self.module.analysis.closure_tag(*function)?;
                Held::Pointer(code::tagged(self.b, record, tag))
            }
            (have, _) => return Err(format!("{have:?} held as a closure set")),
        })
    }

    /// `value` of rank `from` as rank `to` (never narrower).
    pub(in crate::aot::residual) fn widen(
        &mut self,
        value: ir::Value,
        from: u8,
        to: u8,
    ) -> ir::Value {
        super::super::register_emit::widen(self.b, value, from, to)
    }

    /// The word an int32-or-absent kind holds `undefined` or `null` (`have`, held as `held`) as: `undefined`'s
    /// absent word (`closed_code::ABSENT_INT32`), `null`'s own (`closed_code::NULL_INT32`), which a relation reads as
    /// 0; a value that may be either picks by its word (0 for `null`).
    pub(in crate::aot::residual) fn absent_optional(
        &mut self,
        held: Held,
        have: &Val,
    ) -> ir::Value {
        let null = code::constant(self.b, types::I64, code::NULL_INT32);
        let undefined = code::constant(self.b, types::I64, code::ABSENT_INT32);
        self.absent_as(held, have, undefined, null)
    }

    /// The binary64 a Number-or-absent kind holds `undefined` or `null` (`have`, held as `held`) as: `undefined`'s
    /// NaN, `null`'s own NaN (`closed_code::NULL_NUMBER`), which a relation reads as 0; a value that may be either
    /// picks by its word (0 for `null`).
    pub(in crate::aot::residual) fn absent_number(&mut self, held: Held, have: &Val) -> ir::Value {
        let null = code::number(self.b, f64::from_bits(code::NULL_NUMBER));
        let undefined = code::number(self.b, f64::NAN);
        self.absent_as(held, have, undefined, null)
    }

    /// `have`, an absent value held as `held`, as `null`'s or `undefined`'s word of its kind: a
    /// value that may be either picks by its word (0 for `null`).
    fn absent_as(
        &mut self,
        held: Held,
        have: &Val,
        undefined: ir::Value,
        null: ir::Value,
    ) -> ir::Value {
        match (have, held) {
            (Val::Null, _) => null,
            (Val::Nullish(None), Held::Pointer(word)) => {
                code::nonzero_or(self.b, word, undefined, null)
            }
            _ => undefined,
        }
    }
}

/// Whether `kind` is `undefined` or `null` alone, which an `Optional` holds as its absent word
/// (`closed_code::ABSENT_INT32`), a `NumberOptional` as NaN.
pub(in crate::aot::residual) fn absent(kind: &Val) -> bool {
    matches!(kind, Val::Undefined | Val::Null | Val::Nullish(None))
}
