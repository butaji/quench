//! The runtime's atom table (`RuntimeAtoms`) and the seed of each VM's random state.

use super::*;

/// A fresh seed for `Math.random`'s xorshift state, from the process's random hash keys (which
/// the standard library draws from the OS): each VM, like each Node process, has its own
/// sequence. The state must not be zero, which xorshift never leaves.
pub(in crate::vm) fn fresh_random_seed() -> u64 {
    use std::hash::BuildHasher as _;
    if let Some(seed) = crate::clock::fixed_random_seed() {
        return seed;
    }
    std::collections::hash_map::RandomState::new().hash_one(std::time::SystemTime::now()) | 1
}

pub const ROOT_FUNCTION_ID: u32 = 0;

/// The values a call roots besides its arguments: the callee and the receiver.
pub(in crate::vm) const CALL_ROOTS_BESIDE_ARGUMENTS: usize = 2;

/// The arguments a prepared callback's call keeps rooted in its loop's reused slots
/// (`Vm::with_prepared_callback`): the most an array iteration native passes, a reducer's
/// four. A call passing more roots them as `call_value` does.
pub(in crate::vm) const PREPARED_ARGUMENT_ROOTS: usize = 4;

#[derive(Clone, Copy, Default)]
pub struct RuntimeAtoms {
    pub lexical_this: Atom,
    pub new_target: Atom,
    /// The RegExp members the builtin fast paths check on every call.
    pub regexp_exec: Atom,
    pub regexp_flags: Atom,
    pub last_index: Atom,
    /// `regexp::REGEXP_FLAG_ACCESSORS` names, in that order.
    pub regexp_flag_accessors: [Atom; regexp::REGEXP_FLAG_ACCESSORS.len()],
    /// Read by every promise resolution and species lookup.
    pub then: Atom,
    pub constructor: Atom,
    /// The ToPrimitive methods, read by every ToNumber and ToString of an object.
    pub value_of: Atom,
    pub to_string: Atom,
    /// The iterator protocol's step method.
    pub next: Atom,
    /// Canonical key for named function-info lookup; paired with length_atom.
    pub name: Atom,
    /// The empty string, an anonymous function's initial name.
    pub empty: Atom,
    /// An iterator result's keys, in its literal order.
    pub value: Atom,
    pub done: Atom,
    /// The iterator protocol's close method.
    pub iterator_return: Atom,
    /// A property descriptor object's other keys (`value` above), which
    /// `Object.getOwnPropertyDescriptor` writes on every call.
    pub writable: Atom,
    pub(in crate::vm) enumerable: Atom,
    pub(in crate::vm) configurable: Atom,
    pub get: Atom,
    pub set: Atom,
    /// The internal keys a bound function's environment holds its parts under
    /// (`Vm::bound_function_parts`).
    pub bound_target: Atom,
    pub bound_this: Atom,
    pub bound_args: Atom,
    /// The method an Emscripten `memcpy` import's view is copied with (`copy_shape`).
    pub copy_within: Atom,
    /// The names of a Proxy handler's traps (`proxy::ProxyTrap`).
    pub proxy_traps: [Atom; proxy::PROXY_TRAP_COUNT],
}
