//! Which values of a `Val` are objects: the pointer kinds, and those that hold no object or only objects (what an escape
//! walk follows, `frame_objects`).
use super::*;

impl Val {
    /// Whether the code holds it as a pointer: an object, or `null`.
    pub(in crate::aot::residual) fn is_pointer(&self) -> bool {
        matches!(
            self,
            Self::Null
                | Self::Object(_)
                | Self::Ref(_)
                | Self::Nullish(_)
                | Self::Array(..)
                | Self::Arrays(_)
                | Self::Union(..)
                | Self::Bound(_)
                | Self::Closures(..)
                | Self::Failure
                | Self::Str
                | Self::NullishStr
                | Self::Dynamic(..)
        )
    }

    /// Whether every value of it is an object, `null` or `undefined`: no primitive a loose equality would convert to.
    pub(in crate::aot::residual) fn holds_only_objects(&self) -> bool {
        matches!(
            self,
            Self::Null
                | Self::Undefined
                | Self::Object(_)
                | Self::Ref(_)
                | Self::Nullish(_)
                | Self::Array(..)
                | Self::Arrays(_)
                | Self::Union(..)
                | Self::Closure(_)
                | Self::Closures(..)
                | Self::Bound(_)
        )
    }

    /// Whether no value of it is an object: a number, a string, a boolean, `null`, `undefined`, or a primitive word.
    pub(in crate::aot::residual) fn holds_no_object(&self) -> bool {
        self.rank().is_some()
            || self.string()
            || self.primitive_word()
            || matches!(
                self,
                Self::Unset
                    | Self::Undefined
                    | Self::Null
                    | Self::Boolean
                    | Self::Bool(_)
                    | Self::Optional(..)
                    | Self::NumberOptional(_)
            )
    }
}
