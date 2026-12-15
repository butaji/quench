//! The stores of a constructor body that only initializes `this` (`Function::initializer_stores`).
use super::{Atom, Constant, FieldLookup, Register, Traits, WideInstruction};
use smallvec::SmallVec;

/// A store of an initializing body (`Function::initializer_stores`): the field `atom`, at
/// cache site `site`, takes `value`. A private field's store names its private name's home,
/// the class home the body reads from its closure (a `LoadCapture` immediate), and has no site.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InitializerStore {
    pub atom: Atom,
    pub site: u16,
    pub value: InitializerValue,
    pub home: Option<u32>,
}

/// What an initializer store gives its field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InitializerValue {
    /// Parameter `parameter` as passed, or the Number `fallback` where it is falsy.
    Parameter {
        parameter: u16,
        fallback: Option<f64>,
    },
    /// A primitive constant, whatever is passed: `this.id = 0`, `this.parent = void 0`.
    Constant(InitializerConstant),
    /// Numeric binary `operator` of parameter `parameter`, when passed a Number, and the
    /// Number `constant`: `this.y = x + 1`. Any other argument leaves the stores to the body.
    Numeric {
        parameter: u16,
        operator: u8,
        constant: f64,
    },
    /// A fresh object of the constructor a capture and a property chain name, constructed from
    /// primitive constants: `this.color = new NS.Color(0, 0, 0)`; or, where it does not
    /// construct (`NestedConstruct::constructs`), the value that chain reads:
    /// `this.color = Info.defaultColor`.
    Construct(NestedConstruct),
}

/// The most properties a nested construction's constructor is read through.
pub const NESTED_CHAIN: usize = 2;
/// The most constant arguments a nested construction passes.
pub const NESTED_ARGUMENTS: usize = 4;

/// `new <capture>.<chain>(<constants>)`: the constructor read from the captured binding
/// `capture` (a `LoadCapture` immediate) through `chain[..depth]`, called with
/// `arguments[..count]`; or `<capture>.<chain>` itself where it does not `constructs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NestedConstruct {
    pub capture: u32,
    pub chain: [Atom; NESTED_CHAIN],
    pub depth: u8,
    pub arguments: [InitializerConstant; NESTED_ARGUMENTS],
    pub count: u8,
    pub constructs: bool,
}

impl InitializerStore {
    /// The parameter the store reads, if any.
    pub(crate) fn parameter(&self) -> Option<u16> {
        match self.value {
            InitializerValue::Parameter { parameter, .. }
            | InitializerValue::Numeric { parameter, .. } => Some(parameter),
            InitializerValue::Constant(_) | InitializerValue::Construct(_) => None,
        }
    }
}

/// The constants an initializer store writes: those whose value needs no heap cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InitializerConstant {
    Number(f64),
    Boolean(bool),
    Null,
    Undefined,
    /// A string literal: the program's constant at this index, the value its `LoadConst`
    /// yields (`this.type = ""`).
    String(u32),
}

impl InitializerConstant {
    pub(super) fn of(constants: &[Constant], index: usize) -> Option<Self> {
        Some(match constants.get(index)? {
            Constant::Number(number) => Self::Number(*number),
            Constant::Boolean(boolean) => Self::Boolean(*boolean),
            Constant::Null => Self::Null,
            Constant::Undefined => Self::Undefined,
            Constant::String(_) | Constant::StringUnits(_) => {
                Self::String(u32::try_from(index).ok()?)
            }
            _ => return None,
        })
    }

    /// The value the constant stores, a string literal's from the running program's
    /// materialized constants (`program_constant`).
    pub fn value(
        self,
        program_constant: impl FnOnce(usize) -> Option<crate::value::Value>,
    ) -> Option<crate::value::Value> {
        Some(match self {
            Self::Number(number) => crate::value::Value::number(number),
            Self::Boolean(boolean) => crate::value::Value::boolean(boolean),
            Self::Null => crate::value::Value::NULL,
            Self::Undefined => crate::value::Value::UNDEFINED,
            Self::String(index) => return program_constant(index as usize),
        })
    }
}

/// The temporaries an initializing body wrote, latest last: a primitive constant's
/// `LoadConst`, or a numeric `Binary` of a parameter nothing defaults and a Number constant.
#[derive(Default)]
pub(super) struct Temporaries(SmallVec<[(Register, InitializerValue); 4]>);

impl Temporaries {
    /// Consumes the instructions at `pc` that write a temporary (`write`) or make a nested
    /// construction's store (`nested_store`), the latter pushed to `stores`: how many it took.
    pub(super) fn consume(
        &mut self,
        instructions: &[WideInstruction],
        pc: usize,
        (params, fallbacks, constants): (u16, &[Option<f64>], &[Constant]),
        stores: &mut Vec<InitializerStore>,
    ) -> Option<usize> {
        if self.write(instructions.get(pc)?, params, fallbacks, constants) {
            return Some(1);
        }
        let (store, length) = nested_store(instructions, pc, params, constants)?;
        stores.push(store);
        Some(length)
    }

    /// Forgets what `register` held: a record the model does not take wrote it.
    pub(super) fn forget(&mut self, register: Register) {
        self.0.retain(|(written, _)| *written != register);
    }

    /// What temporary `register` holds, if one of these wrote it last.
    pub(super) fn value(&self, register: Register) -> Option<InitializerValue> {
        self.0
            .iter()
            .rev()
            .find(|(written, _)| *written == register)
            .map(|(_, value)| *value)
    }

    /// Records `instruction` when it writes a temporary these model, which writes nothing
    /// else; `false` for any other instruction. `fallbacks` are the parameters' defaults.
    pub(super) fn write(
        &mut self,
        instruction: &WideInstruction,
        params: u16,
        fallbacks: &[Option<f64>],
        constants: &[Constant],
    ) -> bool {
        let op = instruction.op();
        let writes_constant = op.traits().has(Traits::CONSTANT_LOAD);
        if !(writes_constant || op.traits().has(Traits::BINARY_RESULT))
            || instruction.result_flags() != 0
            || instruction.result_register().raw() < params
        {
            return false;
        }
        let value = if writes_constant {
            InitializerConstant::of(constants, instruction.constant_index())
                .map(InitializerValue::Constant)
        } else {
            Self::numeric(instruction, params, fallbacks, constants)
        };
        value
            .map(|value| self.0.push((instruction.result_register(), value)))
            .is_some()
    }

    /// `p op k` of a `Binary`: a numeric operator of a parameter without default and a
    /// Number constant.
    fn numeric(
        binary: &WideInstruction,
        params: u16,
        fallbacks: &[Option<f64>],
        constants: &[Constant],
    ) -> Option<InitializerValue> {
        let parameter = binary
            .operand_b()
            .register_index()
            .filter(|p| p.raw() < params && fallbacks[p.index()].is_none())?;
        let Some(Constant::Number(constant)) = binary
            .operand_c()
            .constant_index()
            .and_then(|index| constants.get(usize::from(index)))
        else {
            return None;
        };
        let operator = binary.binary_operator();
        use oxc_syntax::operator::BinaryOperator;
        (BinaryOperator::Addition as u32..=BinaryOperator::BitwiseAnd as u32)
            .contains(&operator)
            .then_some(InitializerValue::Numeric {
                parameter: parameter.raw(),
                operator: operator as u8,
                constant: *constant,
            })
    }
}

/// The stores a nested construction adds to those of its body: the instructions from pc `at`
/// that read the constructor (`LoadCapture` and a chain of `GetField`), load the constant
/// arguments into the window, construct, and store the result into `this` (or store the read
/// itself, `NestedConstruct::constructs`); with how many
/// instructions they take. The registers they write are the body's temporaries, above its
/// parameters, which nothing else reads.
fn nested_store(
    instructions: &[WideInstruction],
    at: usize,
    params: u16,
    constants: &[Constant],
) -> Option<(InitializerStore, usize)> {
    let load = instructions
        .get(at)
        .filter(|load| load.op().traits().has(Traits::CAPTURE_LOAD) && temporary(load, params))?;
    let (chain, depth, register) =
        constructor_chain(instructions, at + 1, load.result_register(), params);
    (depth > 0).then_some(())?;
    let pc = at + 1 + depth;
    let base = NestedConstruct {
        capture: load.imm(),
        chain,
        depth: depth as u8,
        arguments: [InitializerConstant::Undefined; NESTED_ARGUMENTS],
        count: 0,
        constructs: false,
    };
    nested_read_store(instructions, pc, register, base)
        .or_else(|| nested_construct_store(instructions, pc, register, params, constants, base))
        .map(|(store, end)| (store, end - at))
}

/// `this.f = <capture>.<chain>`: the read itself, stored from the register `register` holds.
/// Returns the store and the pc after it.
fn nested_read_store(
    instructions: &[WideInstruction],
    pc: usize,
    register: Register,
    read: NestedConstruct,
) -> Option<(InitializerStore, usize)> {
    let set = instructions
        .get(pc)
        .filter(|set| set.stores_to_this() && set.register_a() == register)?;
    Some((
        InitializerStore {
            atom: Atom::from_raw(set.imm()),
            site: set.c(),
            value: InitializerValue::Construct(read),
            home: None,
        },
        pc + 1,
    ))
}

/// The constant arguments loaded at pc `at`, the construct call on them and the store of its
/// result into `this`. Returns the store and the pc after it.
fn nested_construct_store(
    instructions: &[WideInstruction],
    at: usize,
    register: Register,
    params: u16,
    constants: &[Constant],
    base: NestedConstruct,
) -> Option<(InitializerStore, usize)> {
    let (arguments, loaded) = constant_arguments(instructions, at, params, constants)?;
    let construct_pc = at + loaded.len();
    let construct = instructions
        .get(construct_pc)
        .filter(|construct| constructs_nested(construct, register))?;
    let super::ConstructArguments::Registers(window) = construct.construct_arguments() else {
        return None;
    };
    if !window_holds(window.count, window.base, &loaded) {
        return None;
    }
    let nested = NestedConstruct {
        arguments,
        count: loaded.len() as u8,
        constructs: true,
        ..base
    };
    construct_result_store(instructions, construct_pc + 1, *construct, nested)
}

/// The store of `constructed`'s result into `this`, at pc `store`, with the nested construct it
/// makes; returns the store and the pc after it.
fn construct_result_store(
    instructions: &[WideInstruction],
    store: usize,
    constructed: WideInstruction,
    construct: NestedConstruct,
) -> Option<(InitializerStore, usize)> {
    let set = instructions
        .get(store)
        .filter(|set| set.stores_to_this() && set.register_a() == constructed.result_register())?;
    Some((
        InitializerStore {
            atom: Atom::from_raw(set.imm()),
            site: set.c(),
            value: InitializerValue::Construct(construct),
            home: None,
        },
        store + 1,
    ))
}

/// Whether a window of `count` registers from `base` holds `loaded`, in order: the constants
/// just loaded.
fn window_holds(count: u16, base: Register, loaded: &[Register]) -> bool {
    usize::from(count) == loaded.len()
        && loaded
            .iter()
            .enumerate()
            .all(|(index, loaded)| *loaded == base.offset(index as u16))
}

/// Whether `instruction` is a construction that takes its callee from `register`, with no
/// flags and no return from the frame.
fn constructs_nested(instruction: &WideInstruction, register: Register) -> bool {
    instruction.op().traits().has(Traits::CONSTRUCTION)
        && instruction.register_b() == register
        && instruction.result_flags() == 0
        && !instruction.returns_from_frame()
}

/// Whether `instruction` writes a temporary: a register above the parameters, no flags.
fn temporary(instruction: &WideInstruction, params: u16) -> bool {
    instruction.result_register().raw() >= params && instruction.result_flags() == 0
}

/// The `GetField` chain from pc `at` reading properties of `register`: the atoms, how many,
/// and the register holding the last read.
fn constructor_chain(
    instructions: &[WideInstruction],
    at: usize,
    mut register: Register,
    params: u16,
) -> ([Atom; NESTED_CHAIN], usize, Register) {
    let mut chain = [Atom::from_raw(0); NESTED_CHAIN];
    let mut depth = 0;
    while let Some((read, atom)) = instructions
        .get(at + depth)
        .filter(|read| {
            read.op().traits().has(Traits::FIELD_LEAF)
                && temporary(read, params)
                && depth < NESTED_CHAIN
        })
        .and_then(|read| match read.field_lookup() {
            Some(FieldLookup::Atom { atom, base, .. })
                if base.register_index() == Some(register) =>
            {
                Some((read, atom))
            }
            _ => None,
        })
    {
        chain[depth] = atom;
        register = read.result_register();
        depth += 1;
    }
    (chain, depth, register)
}

/// The primitive constants the `LoadConst`s from pc `at` write to temporaries, and their registers.
fn constant_arguments(
    instructions: &[WideInstruction],
    at: usize,
    params: u16,
    constants: &[Constant],
) -> Option<(
    [InitializerConstant; NESTED_ARGUMENTS],
    SmallVec<[Register; NESTED_ARGUMENTS]>,
)> {
    let mut arguments = [InitializerConstant::Undefined; NESTED_ARGUMENTS];
    let mut loaded = SmallVec::new();
    while let Some(constant) = instructions.get(at + loaded.len()).filter(|constant| {
        constant.op().traits().has(Traits::CONSTANT_LOAD) && temporary(constant, params)
    }) {
        *arguments.get_mut(loaded.len())? =
            InitializerConstant::of(constants, constant.constant_index())?;
        loaded.push(constant.result_register());
    }
    Some((arguments, loaded))
}
