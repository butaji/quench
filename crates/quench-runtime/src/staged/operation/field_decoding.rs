//! The named property decodes of `Operation`: a named read and a named store or delete.

use crate::bytecode::Atom;
use super::*;

impl<W, P> Operation<W, P> {
    /// The property operations of `decode`: a plain named read, a named store and `delete`.
    #[inline(always)]
    pub fn decode_property(instruction: WideInstruction) -> Option<Self> {
        match instruction.op() {
            Op::GetField => Self::decode_get_field(instruction),
            op @ (Op::Delete | Op::DeleteStrict) => Some(Self::Delete {
                destination: instruction.result_register(),
                base: instruction.register_b(),
                key: instruction.register_c(),
                strict: op.is_strict_store(),
            }),
            op if op.is_field_store() => Some(Self::SetField {
                value: instruction.register_a(),
                base: instruction.field_store_register(),
                atom: Atom::from_raw(instruction.atom_index()),
                site: instruction.cache_site_index(),
                strict: op.is_strict_field_store(),
            }),
            _ => None,
        }
    }

    /// A named read that completes no frame and writes no `this`; a nested lookup's base is the
    /// tier's own (`FieldBase::NESTED`).
    #[inline(always)]
    fn decode_get_field(instruction: WideInstruction) -> Option<Self> {
        if instruction.result_flags() != 0 {
            return None;
        }
        let lookup = instruction.field_lookup()?;
        let base = match lookup {
            FieldLookup::Atom { base, .. } => base,
            FieldLookup::Site(_) => FieldBase(FieldBase::NESTED),
        };
        Some(Self::GetField {
            base,
            lookup,
            destination: instruction.result_register(),
        })
    }
}
