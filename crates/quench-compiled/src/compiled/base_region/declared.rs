//! TypeScript's declared parameter types (`Function::declared_parameters`) as a body's entry facts.
//! A declared type is no proof (TypeScript is unsound), so the body takes it only where the argument
//! facts its callers prove (`ArgFacts`, the body's key) guarantee it: a generic body tests no declared
//! parameter at entry and folds on none, and each row reads it as any unproven value.
//!
//! A declared Number enters as a double (`seen`) where nothing observed it an int, so the existing
//! Number guard of its home (`link::entry_rows`) proves it and the rows of its entry web read it
//! unboxed; its first write starts a web of its own (`repr::representations`), so the fact lasts
//! until then. The other sets a tag alone decides are `EntryGuard`s, kept for parameters the
//! function never writes and the key guarantees, which hold the fact at every row.

use super::super::declared_checks::{
    ARRAY, BASE_TESTED, EntryCheck, OBJECT_PLAIN, STRING, entry_checks,
};
use super::super::region_facts::parameter_register;
use super::arg_facts::{ArgFacts, ExactShape};
use super::function::{ClassProto, ShapeProto};
use super::*;
use quench_runtime::ValueType;
use quench_edge::{LayoutId, ShapeId};
use quench_runtime::bytecode::{Function, Operand};
use quench_runtime::staged::value::language_typeof_index;
use quench_runtime::typed_ir::Type;

#[quench_macros::test_visible]
const fn language(kind: ValueType) -> u16 {
    1 << kind as u16
}

/// The stencil's language bits (`staged::value::language`) are these types' bits.
const _: () = {
    use quench_runtime::staged::value::language as bits;
    assert!(
        language(ValueType::Undefined) == bits::UNDEFINED
            && language(ValueType::Null) == bits::NULL
    );
    assert!(
        language(ValueType::Boolean) == bits::BOOLEAN
            && language(ValueType::Number) == bits::NUMBER
    );
    assert!(
        language(ValueType::Object) == bits::OBJECT
            && language(ValueType::Function) == bits::FUNCTION
    );
    assert!(language(ValueType::String) == bits::STRING);
    assert!(
        bits::ARRAY & bits::OBJECT_PLAIN == 0 && bits::ARRAY & (bits::OBJECT | bits::FUNCTION) == 0
    );
    assert!(bits::OBJECT_PLAIN & (bits::OBJECT | bits::FUNCTION) == 0);
    use quench_runtime::staged::value::language as tier;
    assert!(
        tier::UNDEFINED == bits::UNDEFINED
            && tier::NULL == bits::NULL
            && tier::BOOLEAN == bits::BOOLEAN
    );
    assert!(
        tier::NUMBER == bits::NUMBER
            && tier::OBJECT == bits::OBJECT
            && tier::FUNCTION == bits::FUNCTION
    );
    assert!(tier::STRING == bits::STRING);
    assert!(tier::ARRAY == bits::ARRAY && tier::OBJECT_PLAIN == bits::OBJECT_PLAIN);
};

/// What a declared parameter's entry check gives the b-jit's entry: exactly a Number, proved through the
/// register's representation, or a set of language types (`language` bits), tested by tag at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclaredFact {
    Number,
    Languages(u16),
}

impl DeclaredFact {
    /// The fact `check` gives where this tier's entry test decides it; None for a check this tier does not
    /// decide by a tag. A string is the direct string family word, one tag test (`tag_languages`).
    pub fn of(check: EntryCheck) -> Option<Self> {
        match check {
            EntryCheck::Number => Some(Self::Number),
            EntryCheck::String => Some(Self::Languages(STRING)),
            EntryCheck::Array => Some(Self::Languages(ARRAY)),
            EntryCheck::PlainObject => Some(Self::Languages(OBJECT_PLAIN)),
            EntryCheck::Languages(languages) => {
                (languages & !BASE_TESTED == 0).then_some(Self::Languages(languages))
            }
        }
    }
}

/// Each parameter of `function` with a checkable declared fact, by the register it enters in.
fn declared(function: &Function) -> impl Iterator<Item = (usize, Register, DeclaredFact)> + '_ {
    entry_checks(function).filter_map(|(index, check)| {
        Some((
            index,
            parameter_register(function, index)?,
            DeclaredFact::of(check)?,
        ))
    })
}

/// The registers some instruction of `function` writes.
fn written(function: &Function) -> Bits {
    let mut written = Bits::default();
    for instruction in function.instructions() {
        for register in instruction.written_registers() {
            written.insert(usize::from(register));
        }
    }
    written
}

/// The types the entry holds (`BodySpec::seen`, by register), each declared Number parameter a Number where
/// nothing observed it as an int or another Number. A body's entry web of the register ends at its first
/// write; a region is entered at its loop's header, where only a parameter the function never writes still
/// holds the value it entered with.
pub fn seen(function: &Function, ending: Ending, seen: &[Type]) -> Vec<Type> {
    let written = (ending == Ending::Region).then(|| written(function));
    let mut types = seen.to_vec();
    for (_, register, _) in declared(function).filter(|(_, _, fact)| *fact == DeclaredFact::Number) {
        let kept = written
            .as_ref()
            .is_none_or(|written| !written.contains(usize::from(register)));
        let slot = usize::from(register);
        if kept && types.get(slot).copied().unwrap_or(Type::ANY) == Type::ANY {
            if types.len() <= slot {
                types.resize(slot + 1, Type::ANY);
            }
            types[slot] = Type::NUMBER;
        }
    }
    types
}

/// An entry test of a declared parameter that no Number guard covers. The entry row reads the
/// register's frame slot word and continues only where its language type is one of `languages`
/// as its tag alone decides it: a Number (int32 or double word), `true`/`false`, `null`,
/// `undefined` (the hole is no `undefined`), a direct object family word
/// (`Value::is_direct_object_family`), a direct function word (`Value::direct_function_index`) or a
/// direct string word (`Value::direct_string_index`). Any other word, a heap-decided object or function
/// included, fails the entry with `LaneExit::Entry` before any row runs, as a Number guard's failure does
/// (`Leaves::open`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryGuard {
    pub register: Register,
    pub languages: u16,
    /// The parameter the guard tests, which an argument of a keyed call (`ArgFacts`) names by position.
    pub param: usize,
}

/// The declared language sets of `function`'s parameters that are no Number, that the function never writes, and
/// that the caller's `key` guarantees: the facts that hold at every row, which no entry row tests (the caller did).
pub fn entry_guards(function: &Function, key: &ArgFacts) -> Vec<EntryGuard> {
    let written = written(function);
    declared(function)
        .filter(|(_, register, _)| !written.contains(usize::from(*register)))
        .filter_map(|(param, register, fact)| match fact {
            DeclaredFact::Number => None,
            DeclaredFact::Languages(languages) => Some(EntryGuard {
                register,
                languages,
                param,
            }),
        })
        .filter(|guard| key.guarantees_languages(guard.param, guard.languages))
        .collect()
}

/// The declared Number parameters the function never writes: the entry's Number guard of each
/// (`link::entry_rows`) holds at every row, so a row reading it in its frame slot needs no proof of its own.
pub fn entry_numbers(function: &Function) -> Vec<Register> {
    let written = written(function);
    declared(function)
        .filter(|(_, register, fact)| {
            *fact == DeclaredFact::Number && !written.contains(usize::from(*register))
        })
        .map(|(_, register, _)| register)
        .collect()
}

/// The registers the entry proves plain direct objects, never written: the `Languages(OBJECT_PLAIN)` parameters and
/// each class-typed receiver of `classes` (`class_prototypes`, a direct object the entry tests). `proofs::prove`
/// starts from them, so the inline-cache rows on them take the known-shape form (`Heap::IcKnownGet`,
/// `Heap::IcKnownSet`), whose record indexing assumes a plain object.
pub fn exact_objects(guards: &[EntryGuard], classes: &[ClassProto]) -> Vec<Register> {
    let plain = guards
        .iter()
        .filter(|guard| guard.languages == OBJECT_PLAIN)
        .map(|guard| guard.register);
    plain
        .chain(classes.iter().map(|proto| proto.register))
        .collect()
}

/// The shapes of the receivers that are no argument, and the argument receivers whose exact shape `key` guarantees (one that
/// names a layout is admitted by none, the key's shape naming no layout): the shapes the proofs seed (`ShapeProto`).
pub fn shape_protos(key: &ArgFacts, shapes: &[ShapeProto]) -> Vec<ShapeProto> {
    shapes
        .iter()
        .filter(|proto| {
            // A shape proto names no layout, so one that names a layout is admitted by no caller's shape proof.
            proto.param.is_none_or(|param| {
                proto.layout.is_none()
                    && key.guarantees_shape(
                        param,
                        ExactShape {
                            shape: ShapeId::from_raw(proto.shape),
                            link: None,
                            layout: None,
                        },
                    )
            })
        })
        .copied()
        .collect()
}

/// The prototypes a class-typed parameter's caller guarantees (`DeclaredTypes::declared_parameter_class`): each
/// of `resolved` (`VM::class_prototypes`, observed where the body was compiled) whose parameter the function
/// never writes and whose receiver shape and link `key` guarantees, so the receiver it entered with holds the
/// fact until a row may change it (`proofs::prove`). The layout is kept only where `key` guarantees that layout too.
pub fn class_prototypes(function: &Function, key: &ArgFacts, resolved: &[ClassProto]) -> Vec<ClassProto> {
    let written = written(function);
    resolved
        .iter()
        .filter(|proto| !written.contains(usize::from(proto.register)))
        .filter(|proto| {
            key.guarantees_shape(
                proto.param,
                ExactShape {
                    shape: ShapeId::from_raw(proto.shape),
                    link: Some(proto.link),
                    layout: None,
                },
            )
        })
        .map(|proto| ClassProto {
            layout: proto.layout.filter(|layout| {
                key.guarantees_shape(
                    proto.param,
                    ExactShape {
                        shape: ShapeId::from_raw(proto.shape),
                        link: None,
                        layout: Some(LayoutId::from_raw(*layout)),
                    },
                )
            }),
            ..proto.clone()
        })
        .collect()
}

/// The named read `atom` of a class-typed parameter whose prototype holds the name as a data value (`Known::classes`,
/// already limited to the parameters the function never writes by `class_prototypes`): a held read of the receiver's
/// exact shape and prototype link, checked per use (`Heap::Held`). `proofs::prove` makes it a constant load where the
/// receiver's shape is proven at the row; the prototype's values are a dependency (`Folded::holder`). `None` for any
/// other base or name.
pub fn class_member_read(
    known: Known,
    object: Option<Register>,
    atom: quench_runtime::bytecode::Atom,
    dst: Register,
) -> Option<Decoded> {
    let register = object?;
    let proto = known
        .classes
        .iter()
        .find(|proto| proto.register == register)?;
    let (_, value) = proto.members.iter().find(|(member, _)| *member == atom)?;
    // The link names the class prototype itself, the holder: a chain of one.
    let folded = Folded {
        shape: proto.shape,
        link: proto.link,
        holder: proto.holder,
        depth: 1,
    };
    let row = Decoded::heap(
        Heap::Held,
        Some(dst),
        Some(Source::Register(register)),
        None,
    );
    Some(Decoded {
        hole: *value,
        folded: Some(folded),
        class_read: true,
        ..row
    })
}

/// A `typeof` test of a register the entry proves exactly a direct function (`Languages(FUNCTION)`) or
/// exactly a direct object or array (`OBJECT_PLAIN` and `ARRAY` only: `typeof` of each is `'object'`): the
/// entry test admits no other word, and no instruction writes the register, so the test is that Boolean,
/// written to the destination as a constant. `None` for any other row.
pub fn typeof_fold(guards: &[EntryGuard], instruction: WideInstruction) -> Option<Decoded> {
    if instruction.result_flags() != 0 {
        return None;
    }
    let (destination, source, index, negated) =
        quench_runtime::staged::meaning_facts::typeof_test_parts(
            crate::compiled::decoded(instruction).as_ref(),
        )?;
    let name = language_typeof_index(guard_languages(guards, source)?)?;
    let holds = (index == name) != negated;
    Some(Decoded::number(
        Kind::Move,
        Some(destination),
        Some(Source::Value(Value::boolean(holds).to_bits())),
        None,
        None,
    ))
}

/// The language set of `register` where it is a declared parameter the function never writes and its caller
/// guarantees (`entry_guards`): the set holds at every row.
fn guard_languages(guards: &[EntryGuard], register: Register) -> Option<u16> {
    guards
        .iter()
        .find(|guard| guard.register == register)
        .map(|guard| guard.languages)
}

/// The truth every value of a language set `languages` has, where the set decides it: `null` and
/// `undefined` are falsy, a direct object or function is truthy (`Languages` admits no other word). A
/// set holding a Number, a Boolean or a string may be either, so it has no constant truth.
#[quench_macros::test_visible]
fn constant_truth(languages: u16) -> Option<bool> {
    const FALSY: u16 = language(ValueType::Null) | language(ValueType::Undefined);
    const TRUTHY: u16 =
        language(ValueType::Object) | language(ValueType::Function) | ARRAY | OBJECT_PLAIN;
    if languages & !FALSY == 0 {
        Some(false)
    } else if languages & !TRUTHY == 0 {
        Some(true)
    } else {
        None
    }
}

/// The language of a constant operand that is `null` or `undefined`, `None` for any other operand.
fn nullish_language(constants: &[Value], operand: Operand) -> Option<u16> {
    let word = constants.get(usize::from(operand.constant_index()?))?.to_bits();
    if word == Value::NULL.to_bits() {
        Some(language(ValueType::Null))
    } else if word == Value::UNDEFINED.to_bits() {
        Some(language(ValueType::Undefined))
    } else {
        None
    }
}

/// The result of an equality test of a guarded register with `null` or `undefined` (`x ?? y` and `x?.y`
/// test `!== null` and `!== undefined` strictly; `x == null` loosely): `Some` where the register's language
/// set decides it. A loose test is equal to `null` and `undefined` alone (a direct object is no IsHTMLDDA
/// object, which a heap cell would be).
fn nullish_result(
    guards: &[EntryGuard],
    constants: &[Value],
    instruction: WideInstruction,
) -> Option<bool> {
    let (strict, negated) =
        quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())?;
    let (b, c) = (instruction.operand_b(), instruction.operand_c());
    let (tested, expected) = [(b, c), (c, b)].into_iter().find_map(|(tested, other)| {
        Some((
            tested.register_index()?,
            nullish_language(constants, other)?,
        ))
    })?;
    let languages = guard_languages(guards, tested)?;
    let nullish = language(ValueType::Null) | language(ValueType::Undefined);
    let target = if strict { expected } else { nullish };
    let equal = if languages & !target == 0 {
        true
    } else if languages & target == 0 {
        false
    } else {
        return None;
    };
    Some(equal != negated)
}

/// A conditional jump whose outcome every row of a declared register decides, as an unconditional
/// jump: to its target where taken, else to the next row (as `Nop` is). Covers `JumpTrue`/`JumpFalse` on
/// the register's truthiness (`constant_truth`) and the equality jumps `??`, `?.` and `== null` take
/// (`JumpBinaryFalse`, `nullish_result`). `None` for any other row, or where the entry does not decide it.
pub fn branch_fold(
    guards: &[EntryGuard],
    constants: &[Value],
    pc: u32,
    instruction: WideInstruction,
) -> Option<Decoded> {
    use quench_runtime::staged::meaning_facts::jump_if_parts;
    use quench_runtime::staged::row_facts::RowFacts;
    let operation = crate::compiled::decoded(instruction);
    let taken = if let Some((register, taken, truth)) = jump_if_parts(operation.as_ref()) {
        if truth != quench_runtime::staged::TruthRule::Coercive {
            return None;
        }
        constant_truth(guard_languages(guards, register)?)? == taken
    } else if RowFacts::of(instruction).compare_jump {
        !nullish_result(guards, constants, instruction)?
    } else {
        return None;
    };
    let target = if taken {
        instruction.jump_target()
    } else {
        pc + 1
    };
    Some(Decoded::number(Kind::Jump, None, None, None, Some(target)))
}

