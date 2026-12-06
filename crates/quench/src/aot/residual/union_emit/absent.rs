//! Reads of a union's field that some of its classes lack (`union_emit`): the hole each such class reads, and the
//! load of the classes that hold the field.
use super::*;

/// The value a class lacking a union's field reads, where the field's place holds an int32-or-absent word, a
/// Number (NaN), or an object word (`Word`: `undefined`'s word of the field's kind).
#[derive(Clone, Copy, PartialEq)]
pub(in crate::aot::residual) enum Absent {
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
impl Emitter<'_, '_> {
    /// The value of a named read of field `atom` through a union whose classes partly lack it (`Analysis::split_field`),
    /// where `result` is the read's kind: `None` where no class lacks it. The holders' load is `absent_field`'s.
    pub(in crate::aot::residual) fn absent_union_read(
        &mut self,
        kind: &Val,
        slot: Option<usize>,
        result: &Val,
        atom: u32,
    ) -> Result<Option<(ir::Value, closed::Rep)>, String> {
        let (Val::Union(classes, _), Some(slot)) = (kind, slot) else {
            return Ok(None);
        };
        let Some((holders, _)) = self.module.analysis.split_field(&classes.get(), atom) else {
            return Ok(None);
        };
        let (offset, field) = self.module.analysis.field_place(&holders, atom)?;
        let absent_kind = absent_of(result, &field)?;
        let Held::Pointer(object) = self.read(slot, kind) else {
            return Err("a union's field read of no object".into());
        };
        let place = super::super::object_emit::place(offset, &field)?;
        Ok(Some(self.absent_field(
            object,
            &holders,
            place,
            absent_kind,
        )))
    }

    /// A read of field `atom` through a union whose `absent` classes lack it (`Analysis::split_field`): the `holders`
    /// load the field at `place` by the object's class word, the others read `undefined` as `absent` says: the absent
    /// word of an int32-or-absent field, the NaN of a `NumberOptional` one, or `undefined`'s word of a pointer kind. The
    /// two join at a block.
    /// The value a class lacking the field reads: the absent word, the NaN, or `undefined`'s word of the kind.
    fn absent_value(&mut self, absent: Absent) -> ir::Value {
        match absent {
            Absent::Int32 => code::constant(self.b, types::I64, code::ABSENT_INT32),
            Absent::Nan => code::number(self.b, f64::NAN),
            Absent::Word(bits) => code::constant(self.b, self.module.pointer, bits),
        }
    }

    pub(in crate::aot::residual) fn absent_field(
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
}

/// The hole a read of a union's field takes for the classes lacking it, as the read's `result` kind holds it, of a field
/// of kind `field`.
fn absent_of(result: &Val, field: &Val) -> Result<Absent, String> {
    let int32 = field.held_rank() == Some(kinds::RANK_INT32);
    Ok(match (result, field) {
        (Val::Optional(..), _) if int32 => Absent::Int32,
        (Val::NumberOptional(_), field)
            if field.held_rank() == Some(kinds::RANK_NUMBER)
                || matches!(field, Val::NumberOptional(_)) =>
        {
            Absent::Nan
        }
        // A pointer field whose read joins `undefined` in: the classes lacking it read `undefined` as the kind does.
        (result, field) if field.is_pointer() && field.join(&Val::Undefined) == *result => {
            Absent::Word(undefined_word(result))
        }
        _ => return Err(format!("a union's field of {field:?} read as {result:?}")),
    })
}
