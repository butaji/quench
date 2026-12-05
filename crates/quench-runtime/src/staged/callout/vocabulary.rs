//! The VM operations of the staged rows as data: the `CallOut` enum and the tag byte each of its
//! variants passes as a helper-call row's immediate.

use super::super::spread::Passing;
use super::super::{Arguments, Protocol, Register};
use crate::bytecode::{FieldLookup, Operand};

/// The tag byte of each `CallOut`, which a helper-call row passes as its immediate.
pub(crate) const TAG_EQUALITY: u8 = 0;
pub(crate) const TAG_BINARY: u8 = 1;
pub(crate) const TAG_PROPERTY_KEY: u8 = 2;
pub(crate) const TAG_PROTOCOL: u8 = 3;
pub(crate) const TAG_FOR_IN_NEXT: u8 = 4;
pub(crate) const TAG_LOAD_ENV_LOCAL: u8 = 5;
pub(crate) const TAG_STORE_ENV_LOCAL: u8 = 6;
pub(crate) const TAG_ARGUMENTS_LENGTH: u8 = 7;
pub(crate) const TAG_GLOBAL_WRITE: u8 = 8;
pub(crate) const TAG_GLOBAL_TYPEOF: u8 = 9;
pub(crate) const TAG_SPREAD: u8 = 10;
pub(crate) const TAG_DELETE: u8 = 11;
pub(crate) const TAG_LOAD_NAME: u8 = 12;
pub(crate) const TAG_SUPER_CALL: u8 = 13;
pub(crate) const TAG_DECIDE: u8 = 14;
pub(crate) const TAG_ENUMERATED_GET: u8 = 15;
pub(crate) const TAG_CLONE_ENV: u8 = 16;
pub(crate) const TAG_ARGUMENT_GET: u8 = 17;
// merge: HEAD's Accessor keeps its variant (used by vm/call_out.rs) under a fresh tag, since theirs took 16 and 17.
pub(crate) const TAG_ACCESSOR: u8 = 18;
pub(crate) const TAG_TO_NUMERIC: u8 = 19;
pub(crate) const TAG_INC_DEC: u8 = 20;
pub(crate) const TAG_UNARY: u8 = 21;
pub(crate) const TAG_STORE_FIELD: u8 = 22;
pub(crate) const TAG_STORE_ELEMENT: u8 = 23;
pub(crate) const TAG_LOAD_FIELD: u8 = 24;
pub(crate) const TAG_LOAD_ELEMENT: u8 = 25;
pub(crate) const TAG_DECIDE_OPERAND: u8 = 26;
pub(crate) const TAG_GLOBAL_LEXICAL_LOAD: u8 = 27;
pub(crate) const TAG_GLOBAL_LEXICAL_STORE: u8 = 28;

/// A VM operation and the registers and immediates it reads: plain data, whose tag byte
/// (`repr(u8)`) and fields a helper-call row passes as immediates.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum CallOut {
    /// `left == right`, or `===` where `strict`, negated for `!=` and `!==`, by the VM's full
    /// equality: strings and BigInts compare by contents, a conversion may run guest code.
    Equality {
        left: Operand,
        right: Operand,
        strict: bool,
        negated: bool,
    } = TAG_EQUALITY,
    /// `left operator right` by the VM's `Vm::binary`: a string or BigInt relation or operator,
    /// `instanceof`, `in`. An operand may be a program constant (`Operand::constant`).
    Binary {
        left: Operand,
        right: Operand,
        operator: u32,
    } = TAG_BINARY,
    /// ToPropertyKey of `source` (`Vm::to_property_key`): a Number allocates, an object runs
    /// guest code.
    PropertyKey { source: Register } = TAG_PROPERTY_KEY,
    /// An iteration or spread step over its operand registers (`Protocol`).
    Protocol {
        step: Protocol,
        operands: [Option<Register>; 2],
    } = TAG_PROTOCOL,
    /// The next key of the for-in state in `state`; `Value::DELETED`, which no key is, once
    /// none is left.
    ForInNext { state: Register } = TAG_FOR_IN_NEXT,
    /// The environment local `slot` of the running frame, by the binding rules.
    LoadEnvLocal { slot: u16 } = TAG_LOAD_ENV_LOCAL,
    /// `source` to the environment local `slot` of the running frame, by the binding rules (a
    /// `with` scope, TDZ, a constant), `initialize` where it declares the binding.
    StoreEnvLocal {
        source: Register,
        slot: u16,
        initialize: bool,
    } = TAG_STORE_ENV_LOCAL,
    /// The length of the arguments binding in local `slot`.
    ArgumentsLength { slot: u16 } = TAG_ARGUMENTS_LENGTH,
    /// The element `index` of the arguments binding in local `slot` (the VM's read, by the binding rules).
    ArgumentGet { index: Register, slot: u16 } = TAG_ARGUMENT_GET,
    /// `source` to the global name `atom` through cache `site`, `initialize` for a declaration.
    GlobalWrite {
        source: Register,
        atom: u32,
        site: u16,
        initialize: bool,
    } = TAG_GLOBAL_WRITE,
    /// The `typeof` name of the global `atom` through cache `site`.
    GlobalTypeof { atom: u32, site: u16 } = TAG_GLOBAL_TYPEOF,
    /// The script-top-level binding `declaration` names, read through cache `site` (`LoadGlobalLexical`).
    GlobalLexicalLoad { declaration: u32, site: u16 } = TAG_GLOBAL_LEXICAL_LOAD,
    /// `source` to the script-top-level binding `declaration` names, through cache `site`, `initialize`
    /// for a declaration (`StoreGlobalLexical`).
    GlobalLexicalStore {
        source: Register,
        declaration: u32,
        site: u16,
        initialize: bool,
    } = TAG_GLOBAL_LEXICAL_STORE,
    /// `delete base[key]` by the VM's `delete_reference_property_mode`, which throws on a
    /// refusal where `strict` or the running function is strict.
    Delete {
        base: Register,
        key: Register,
        strict: bool,
    } = TAG_DELETE,
    /// The value of the name `atom` through cache `site`, by the binding rules of the running
    /// frame (`Vm::load_name`: a `with` scope, a global, an uninitialized binding).
    LoadName { atom: u32, site: u16 } = TAG_LOAD_NAME,
    /// `callee` called with `receiver` and the arguments a spread makes of the registers in
    /// `arguments` (`Passing`), by the VM's call: the argument iteration runs guest code.
    Spread {
        callee: Register,
        receiver: Register,
        arguments: Arguments,
        passing: Passing,
    } = TAG_SPREAD,
    /// `callee` constructed by `super(...)` with the arguments in `arguments`, by the VM's
    /// construction with the running activation's `new.target`.
    SuperCall {
        callee: Register,
        arguments: Arguments,
        passing: Passing,
    } = TAG_SUPER_CALL,
    /// `left operator right` decided by the VM (`Vm::binary_truthy`): a comparison jump's slow
    /// case. It defines no register; its answer is a canonical boolean, which a lane's helper
    /// reports as its status (`LANE_CALL_HOLDS`).
    Decide {
        left: Register,
        right: Register,
        operator: u32,
    } = TAG_DECIDE,
    /// `left operator right` decided by the VM as `Decide` is, where either operand may be a program constant
    /// (`Operand::constant`): the truth of the general `Binary` result (`ToBoolean`, `Vm::binary`). Used by a
    /// comparison jump whose operand is a constant the words do not decide.
    DecideOperand {
        left: Operand,
        right: Operand,
        operator: u32,
    } = TAG_DECIDE_OPERAND,
    /// `base[key]` of a for-in's enumerated read whose state's memo did not answer: the element read.
    EnumeratedGet { base: Register, key: Register } = TAG_ENUMERATED_GET,
    /// The running activation's environment cloned by environment clone plan `plan`, the copy a
    /// `for (let ...)` iteration's closures capture. It defines no register.
    CloneEnv { plan: u32 } = TAG_CLONE_ENV,
    /// The `[[Get]]` of `atom` on `receiver` through cache `site` by the VM's field read
    /// (`Vm::get_field_cached`): where the site cached a getter, the getter runs by the
    /// interpreter's own activation (`call_value`) with `receiver` as `this`. The getter is the
    /// site's cached accessor, which no register holds, so the VM resolves it from the site.
    #[allow(dead_code)]
    Accessor {
        receiver: Register,
        atom: u32,
        site: u16,
    } = TAG_ACCESSOR,
    /// ToNumeric of `source` (`Vm::to_numeric`): a non-Number value's conversion, which may run guest code.
    ToNumeric { source: Register } = TAG_TO_NUMERIC,
    /// The `++` (or `--`) of `source` (`decrement`) by the VM's update: a Number's step, else ToNumeric and
    /// the BigInt update (`Vm::inc_dec_value`). Defines the updated value.
    IncDec { source: Register, decrement: bool } = TAG_INC_DEC,
    /// The unary operator `operator` (a `UnaryOperator`) of `value` by the VM's `unary`: a non-int32
    /// operand's negation, plus or bitwise not. Defines the result.
    Unary { operator: u32, value: Register } = TAG_UNARY,
    /// `object.atom = value` through cache `site` by the VM's named store (`Vm::set_field_cached`), which
    /// refuses by throwing where `strict`. `object` is the register the store names, or `None` for the frame's
    /// `this` (a store to `this`, which the VM reads with `checked_this_binding`). Defines no register.
    StoreField {
        object: Option<Register>,
        value: Register,
        atom: u32,
        site: u16,
        strict: bool,
    } = TAG_STORE_FIELD,
    /// `object[index] = value` by the VM's keyed store (`Vm::set_index_mode`), strict where `strict` or the
    /// running function is. The value is the operand list's one register (`Arguments::Window`). Defines no register.
    StoreElement {
        object: Register,
        index: Register,
        value: Register,
        strict: bool,
    } = TAG_STORE_ELEMENT,
    /// The named read `lookup` (`Vm::load_field_step`): a site's nested chain, or an atom read of its base
    /// through the cache, a getter running in place where the frame takes it. Defines the read's value.
    LoadField { lookup: FieldLookup } = TAG_LOAD_FIELD,
    /// `base[key]` by the VM's indexed read (`Vm::load_element_step`), a symbol key's getter in place as
    /// `LoadField`'s. Defines the read's value.
    LoadElement { base: Operand, key: Operand } = TAG_LOAD_ELEMENT,
}
