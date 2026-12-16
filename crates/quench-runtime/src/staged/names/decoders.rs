//! Decoding of the name, environment and iteration opcodes into staged operations, and the global
//! lexical access a record names. Each decoder is a route: an opcode it does not name goes to the next.
use crate::staged::Operation;
use super::super::{
    protocol_classes, protocol_literals, protocol_owned, protocol_values, protocol_wasm, spread,
};
use super::*;
use crate::bytecode::{Op, WideInstruction};

/// The parts of a protocol step: the step, the register it defines, and its operand registers.
type ProtocolParts = (Protocol, Option<Register>, [Option<Register>; 2]);

/// The staged operation `instruction` denotes among the name, environment and iteration
/// opcodes; `None` for any other opcode.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn decode<W, P>(instruction: WideInstruction) -> Option<Operation<W, P>> {
    Some(match instruction.op() {
        Op::CloneEnv => Operation::CloneEnv {
            plan: instruction.imm() & ENVIRONMENT_CLONE_PLAN_MASK,
        },
        Op::LoadEnvLocal => Operation::LoadEnvLocal {
            destination: instruction.result_register(),
            slot: crate::staged::window_slot(instruction.imm()),
        },
        Op::StoreEnvLocal => Operation::StoreEnvLocal {
            source: instruction.register_a(),
            slot: crate::staged::window_slot(instruction.imm()),
            result: instruction.optional_register_b(),
            initialize: instruction
                .boolean_field(crate::bytecode::InstructionField::C)
                .unwrap_or(false),
        },
        Op::ArgumentsLength => Operation::ArgumentsLength {
            destination: instruction.result_register(),
            slot: crate::staged::window_slot(instruction.imm()),
        },
        Op::ArgumentGet => Operation::ArgumentGet {
            destination: instruction.result_register(),
            index: instruction.register_b(),
            slot: crate::staged::window_slot(instruction.imm()),
        },
        _ => return decode_global(instruction),
    })
}

/// The global and lexical name opcodes of `decode`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decode_global<W, P>(instruction: WideInstruction) -> Option<Operation<W, P>> {
    Some(match instruction.op() {
        Op::LoadNameTypeof => Operation::GlobalTypeof {
            destination: instruction.result_register(),
            atom: instruction.atom_index(),
            site: instruction.cache_site_index(),
        },
        Op::SetFunctionName => Operation::SetFunctionName {
            function: instruction.register_a(),
            name: instruction.atom_index(),
            site: instruction.cache_site_index(),
        },
        Op::StoreName => Operation::GlobalWrite {
            source: instruction.register_a(),
            atom: instruction.atom_index(),
            site: instruction.cache_site_index(),
            initialize: instruction.boolean_field(crate::bytecode::InstructionField::B)?,
        },
        Op::LoadGlobalLexical => Operation::GlobalLexicalLoad {
            destination: instruction.result_register(),
            declaration: instruction.imm(),
            site: instruction.cache_site_index(),
        },
        Op::StoreGlobalLexical => Operation::GlobalLexicalStore {
            source: instruction.register_a(),
            declaration: instruction.imm(),
            site: instruction.cache_site_index(),
            initialize: instruction.boolean_field(crate::bytecode::InstructionField::B)?,
        },
        _ => return decode_iteration(instruction),
    })
}

/// The for-in and iterator-cleanup opcodes of `decode`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decode_iteration<W, P>(instruction: WideInstruction) -> Option<Operation<W, P>> {
    Some(match instruction.op() {
        Op::ForInNext => Operation::ForInNext {
            destination: instruction.result_register(),
            state: instruction.register_b(),
        },
        Op::GetEnumerated => Operation::EnumeratedGet {
            destination: instruction.result_register(),
            base: instruction.register_b(),
            key: instruction.register_c(),
            state: crate::bytecode::ImmediateLayout::register_pair(instruction.imm()).0,
        },
        Op::IteratorCleanupPush => Operation::IteratorCleanupPush {
            iterator: instruction.register_a(),
            done: instruction.register_b(),
        },
        Op::IteratorCleanupPop => Operation::IteratorCleanupPop,
        _ => return decode_protocol(instruction),
    })
}

/// The iteration and spread steps of `decode`, with the registers `Vm::call_out` reads.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decode_protocol<W, P>(instruction: WideInstruction) -> Option<Operation<W, P>> {
    let (step, destination, operands) = match instruction.op() {
        Op::AppendArray => append_array_parts(instruction)?,
        Op::GetIterator => register_b_step(Protocol::GetIterator, instruction),
        Op::ForInStart => register_b_step(Protocol::ForInStart, instruction),
        Op::IteratorClose => register_b_step(Protocol::IteratorClose, instruction),
        Op::IteratorCall => iterator_call_parts(instruction),
        Op::CloseScope => close_scope_parts(instruction),
        Op::ConstantFieldsHeld => register_b_step(
            Protocol::ConstantFieldsHeld {
                site: instruction.cache_site_index(),
            },
            instruction,
        ),
        Op::RestLength => register_b_step(
            Protocol::RestView {
                get: false,
                fixed: instruction.array_length(),
                rest: instruction.register_b(),
            },
            instruction,
        ),
        Op::RestGet => rest_get_parts(instruction),
        _ => return decode_host_protocol(instruction),
    };
    let protocol = Operation::Protocol {
        step,
        destination,
        operands,
    };
    Some(protocol)
}

/// `IteratorCall`: the next, state and control of the window from register A, its results written from A+4.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn iterator_call_parts(instruction: WideInstruction) -> ProtocolParts {
    let step = protocol_values::ValueStep::IteratorCall {
        base: instruction.register_a(),
        count: instruction.element_count(),
    };
    (Protocol::Value(step), None, [None, None])
}

/// `CloseScope`: the error in register A, and the window of values it closes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn close_scope_parts(instruction: WideInstruction) -> ProtocolParts {
    let step = protocol_values::ValueStep::CloseScope {
        window: instruction.register_window(),
    };
    (Protocol::Value(step), None, [Some(instruction.register_a()), None])
}

/// `RestGet`: `rest[key]` of the rest view, reading the key and the rest register.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn rest_get_parts(instruction: WideInstruction) -> ProtocolParts {
    (
        Protocol::RestView {
            get: true,
            fixed: instruction.array_length(),
            rest: instruction.register_c(),
        },
        Some(instruction.result_register()),
        [
            Some(instruction.register_b()),
            Some(instruction.register_c()),
        ],
    )
}

/// `AppendArray`: its length and spread flag, reading the array and the optional element operand.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn append_array_parts(instruction: WideInstruction) -> Option<ProtocolParts> {
    let step = Protocol::AppendArray {
        length: instruction.array_length(),
        spread: instruction.boolean_field(crate::bytecode::InstructionField::C)?,
    };
    Some((
        step,
        None,
        [
            Some(instruction.register_a()),
            instruction.optional_register_b(),
        ],
    ))
}

/// A protocol step that reads its register `b` operand and defines its result.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn register_b_step(step: Protocol, instruction: WideInstruction) -> ProtocolParts {
    (
        step,
        Some(instruction.result_register()),
        [None, Some(instruction.register_b())],
    )
}

/// The decoder of each protocol family, in the order a record tries them, each with the `Protocol` variant its step
/// is wrapped in. Its `decode` returns the step with its defined register and operands; the spread decoder answers the rest.
macro_rules! protocol_families {
    ($($family:ident => $variant:ident),* $(,)?) => {
        /// The steps the literal, class, value, owned-variable and Wasm decoders own, and the spread
        /// decoder's for the rest.
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn decode_host_protocol<W, P>(instruction: WideInstruction) -> Option<Operation<W, P>> {
            // A sequence of tests, not `Option::or_else`: its closures left out of line kept every
            // decoder's test at run time in a row whose opcode is a constant (`generated_row`).
            let (step, destination, operands) = $(
                if let Some((step, destination, operands)) = $family::decode(instruction) {
                    (Protocol::$variant(step), destination, operands)
                } else
            )* {
                return spread::decode(instruction);
            };
            Some(Operation::Protocol {
                step,
                destination,
                operands,
            })
        }
    };
}

protocol_families! {
    protocol_literals => Literal,
    protocol_classes => Class,
    protocol_values => Value,
    protocol_owned => Owned,
    protocol_wasm => Wasm,
}

impl<W, P> Operation<W, P> {
    /// The name read `instruction` (`LoadName`, or a call's `LoadNameCall`) denotes under the
    /// tier's `proof` of the global it names; `None` for any other opcode.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_load_name(instruction: WideInstruction, proof: P) -> Option<Self> {
        let receiver = match instruction.op() {
            Op::LoadName => None,
            Op::LoadNameCall => Some(instruction.register_b()),
            _ => return None,
        };
        Some(Self::LoadName {
            destination: instruction.result_register(),
            atom: instruction.atom_index(),
            site: instruction.cache_site_index(),
            receiver,
            proof,
        })
    }
}

/// A record's access of a script-top-level lexical by its declaration index (`LoadGlobalLexical`,
/// `StoreGlobalLexical`): the declaration, and whether the access stores, an initialization
/// (the declaration's own, which ends the binding's dead zone) where `initialize`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GlobalLexicalAccess {
    pub declaration: u32,
    pub store: bool,
    pub initialize: bool,
}

/// The global lexical access `instruction` makes, read off its staged row; `None` for any other
/// record. A tier resolves the declaration to its binding once, where it compiles
/// (`Function::global_lexical_declaration` of the program's root).
pub fn global_lexical_access(instruction: WideInstruction) -> Option<GlobalLexicalAccess> {
    match decode::<(), ()>(instruction)? {
        Operation::GlobalLexicalLoad { declaration, .. } => Some(GlobalLexicalAccess {
            declaration,
            store: false,
            initialize: false,
        }),
        Operation::GlobalLexicalStore {
            declaration,
            initialize,
            ..
        } => Some(GlobalLexicalAccess {
            declaration,
            store: true,
            initialize,
        }),
        _ => None,
    }
}
