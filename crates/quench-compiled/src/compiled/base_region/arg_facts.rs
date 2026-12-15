//! The facts a caller proves of a call's arguments (`quench_facts::call_facts::ArgFacts`): the key a callee variant is
//! selected by. The key's types live in quench-rows, the vocabulary both the runtime's direct callees and this compiler
//! name; this module holds only what the compiler proves: which language bits a proof of a direct object admits.

use super::super::declared_checks::{ARRAY, FUNCTION, OBJECT, OBJECT_PLAIN};
pub use quench_facts::call_facts::{ArgFact, ArgFacts, Forget, ExactShape, ReturnFact};

/// The language bits a proof of a direct object admits: the object family (which holds arrays and plain objects), arrays,
/// plain objects and functions. A caller's object proof does not name which of these the value is, so the fact names all.
const DIRECT_OBJECTS: u16 = OBJECT | ARRAY | OBJECT_PLAIN | FUNCTION;

/// A direct object the caller proved, with the exact shape it proved of it, if any (`Proved::holds`).
pub const fn direct_object(shape: Option<ExactShape>) -> ArgFact {
    ArgFact::new(DIRECT_OBJECTS, shape)
}

/// Whether `fact` proves its value a direct object: every language it allows is an object's (`direct_object`).
pub const fn is_direct_object(fact: ArgFact) -> bool {
    fact.within(DIRECT_OBJECTS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiled::declared_checks::NUMBER;

    #[test]
    fn object_languages_cover_only_their_subsets() {
        let key = ArgFacts::of_call(0, 1, |_| direct_object(None));
        assert!(key.guarantees_languages(0, DIRECT_OBJECTS | NUMBER));
        assert!(!key.guarantees_languages(0, OBJECT_PLAIN));
        assert!(!ArgFacts::UNKNOWN.guarantees_languages(0, u16::MAX - 1));
    }
}
