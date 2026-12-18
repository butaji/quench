//! Resolve program constants at their binding time. Stencils only take words.
use super::{Binding, Constant, TextId, Type};

impl Constant {
    /// The non-string pool constants available before materialization. A string's text is the
    /// set's to give (`ProgramSet::text`), so a string pool index types as `None` here.
    pub fn from_pool(program: &crate::ResidualProgram, index: usize) -> Option<Self> {
        use crate::Value;
        use crate::bytecode::Constant as Pool;
        let value = match program.constants.get(index)? {
            Pool::Number(number) => Value::number(*number),
            Pool::ExactInt64(integer) => Value::integer(i32::try_from(*integer).ok()?),
            Pool::Float64(float) => Value::from_float_bits64(float.to_bits()),
            Pool::Boolean(boolean) => Value::boolean(*boolean),
            Pool::Null => Value::NULL,
            Pool::Undefined => Value::UNDEFINED,
            _ => return None,
        };
        Some(Self::untyped(value))
    }

    /// The string constant of text id `text`, a literal with no machine address yet.
    pub(in crate::staged) fn text(text: TextId) -> Self {
        Self {
            value: crate::Value::UNDEFINED,
            ty: Type::language(crate::ValueType::String),
            binding: Binding::Text(text),
        }
    }

    pub(in crate::staged) fn argument(index: u32) -> Self {
        Self {
            binding: Binding::Argument(index),
            ..Self::untyped(crate::Value::UNDEFINED)
        }
    }

    #[inline]
    pub fn string_index(self) -> Option<TextId> {
        match self.binding {
            Binding::Text(index) => Some(index),
            _ => None,
        }
    }

    /// Deferred bindings have no word to compare until materialized.
    #[inline]
    pub fn immediate(self) -> Option<crate::Value> {
        matches!(self.binding, Binding::Word).then_some(self.value)
    }
}

#[cfg(test)]
#[path = "bindings/tests.rs"]
mod tests;
