//! The field a union reads where some of its classes lack it (`absent_union_read`): the absent word of an
//! int32-or-absent field, the NaN of a number-optional one, or `undefined`'s word of a pointer kind.
use super::super::register_emit::UNDEFINED_WORD;
use super::*;

/// The value a class lacking a union's field reads, where the field's place holds an int32-or-absent word, a
/// Number (NaN), or an object word (`Word`: `undefined`'s word of the field's kind).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Absent {
    Int32,
    Nan,
    Word(i64),
}

/// `undefined`'s word in a pointer kind that may hold it: a closure set's absent member is its word 0 (`conform_absent`),
/// else `UNDEFINED_WORD`, which `Nullish` and `Union` read it as.
fn undefined_word(kind: &Val) -> i64 {
    match kind {
        Val::Closures(_, true) => 0,
        _ => UNDEFINED_WORD,
    }
}

/// The absent value of a union's field of kind `field` read as `result` (`absent_union_read`).
pub(super) fn absent_of(result: &Val, field: &Val) -> Result<Absent, String> {
    let int32 = field.held_rank() == Some(kinds::RANK_INT32);
    match (result, field) {
        (Val::Optional(..), _) if int32 => Ok(Absent::Int32),
        (Val::NumberOptional(_), field)
            if field.held_rank() == Some(kinds::RANK_NUMBER)
                || matches!(field, Val::NumberOptional(_)) =>
        {
            Ok(Absent::Nan)
        }
        // A pointer field whose read joins `undefined` in: the classes lacking it read `undefined` as the kind does.
        (result, field) if field.is_pointer() && field.join(&Val::Undefined) == *result => {
            Ok(Absent::Word(undefined_word(result)))
        }
        _ => Err(format!("a union's field of {field:?} read as {result:?}")),
    }
}

impl Emitter<'_, '_> {
    /// A read of field `atom` through a union whose `absent` classes lack it (`Analysis::split_field`): the `holders`
    /// load the field at `place` by the object's class word, the others read the `absent` word (`absent_value`).
    /// The two join at a block.
    pub(super) fn absent_field(
        &mut self,
        object: ir::Value,
        holders: &[u32],
        place: sealed::Place,
        absent: Absent,
    ) -> (ir::Value, closed::Rep) {
        let word = closed::field_read(self.b, object, sealed::Place::word(0, sealed::Held::Word));
        let (ty, rep) = match absent {
            Absent::Int32 => (types::I64, closed::Rep::Optional),
            Absent::Nan => (types::F64, closed::Rep::Float64),
            Absent::Word(_) => (self.module.pointer, closed::Rep::Word),
        };
        let merge = self.b.create_block();
        self.b.append_block_param(merge, ty);
        let holder = self.b.create_block();
        let missing = self.b.create_block();
        let arms: Vec<(u32, ir::Block)> = holders.iter().map(|class| (*class, holder)).collect();
        code::dispatch(self.b, word, &arms, missing);
        self.b.switch_to_block(holder);
        let value = closed::field_read(self.b, object, place);
        let value = if absent == Absent::Int32 {
            code::sign_extended(self.b, value)
        } else {
            value
        };
        code::jump(self.b, merge, &[value]);
        self.b.switch_to_block(missing);
        let none = self.absent_value(absent);
        code::jump(self.b, merge, &[none]);
        self.b.switch_to_block(merge);
        (self.b.block_params(merge)[0], rep)
    }

    /// The word a class lacking the field reads (`absent_field`): the absent word, the NaN, or `undefined`'s word.
    fn absent_value(&mut self, absent: Absent) -> ir::Value {
        match absent {
            Absent::Int32 => code::constant(self.b, types::I64, code::ABSENT_INT32),
            Absent::Nan => code::number(self.b, f64::NAN),
            Absent::Word(bits) => code::constant(self.b, self.module.pointer, bits),
        }
    }
}
