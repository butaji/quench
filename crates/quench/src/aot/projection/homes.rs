//! A closed function's registers as the closed frame's homes (`closed::Homes`): each a variable per class of
//! representation the solve's facts name for it over the whole function (`Reps`: a register the bytecode reuses for
//! a Number here and a string there keeps both), read with the solve's slot before the step (so the rows fold every
//! guard the facts decide, and the slot's class picks the home), written in the home of the value's class.
use quench_layers::engine::closed::{Homes, Rep, rep_slot};
use quench_layers::engine::closed_code::frontend::{Builder, Variable};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{Operand, OperandKind, Register};
use quench_runtime::staged::abstract_frame::{Snapshot, Slot};
use quench_runtime::staged::closed_numbers::Absent;
use quench_runtime::typed_ir::{Reals, Type};

pub(super) use quench_layers::engine::closed::{int32_slot, rep_of, text_word};
use quench_layers::engine::closed::{join, optional};

/// The classes of representation one register may need a home in: an int32, a binary64, a word, a byte, an
/// int32-or-`undefined`. A register
/// the bytecode reuses for an int32 here and a binary64 there keeps both Number homes, so each read takes the one its
/// slot proves and an int32 never travels through a binary64 it must convert back.
const CLASSES: usize = 5;
/// The classes of the two Number homes, each written beside the other (`Registers::write`).
const INT32: usize = 0;
const FLOAT64: usize = 1;
/// The class of an object's or string's word.
const WORD: usize = 2;
/// The class of a boolean's byte.
const BYTE: usize = 3;
/// The class of an int32-or-`undefined` (`Rep::Optional`), kept beside the Number homes.
const OPTIONAL: usize = 4;

fn class(rep: Rep) -> Option<usize> {
    match rep {
        Rep::Int32 => Some(INT32),
        Rep::Float64 => Some(FLOAT64),
        Rep::Word => Some(WORD),
        Rep::Optional => Some(OPTIONAL),
        Rep::Byte => Some(BYTE),
        Rep::Static => None,
    }
}

/// The class of the value the solve holds in `slot`: a Number's by the proof `rep_of` takes for an int32.
fn class_of_slot(slot: Slot) -> usize {
    let number = slot.ty != Type::NEVER && slot.ty.is_subtype(Type::NUMBER);
    if int32_slot(slot) {
        INT32
    } else if number {
        FLOAT64
    } else if slot.ty == Type::language(quench_runtime::ValueType::Boolean) {
        BYTE
    } else if slot.ty == optional() {
        OPTIONAL
    } else {
        WORD
    }
}

/// A register's representations over a function: one per class its definitions need, and whether some definition
/// is a value the build holds whole (which no home keeps).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Reps {
    classes: [Option<Rep>; CLASSES],
    held: bool,
}

impl Reps {
    /// These with a definition of representation `rep` added.
    pub(super) fn with(mut self, rep: Option<Rep>) -> Result<Self, String> {
        match rep.map(|rep| (rep, class(rep))) {
            None => {}
            Some((_, None)) => self.held = true,
            Some((rep, Some(at))) => self.classes[at] = join(self.classes[at], Some(rep))?,
        }
        Ok(self)
    }

    /// The register's one representation: its one home's, or `Static` where the build holds every value it is
    /// defined with; `None` where it is never defined or keeps homes of several classes.
    pub(super) fn one(&self) -> Option<Rep> {
        let mut kept = self.classes.iter().flatten();
        match (kept.next(), kept.next()) {
            (Some(&rep), None) => Some(rep),
            (None, _) if self.held => Some(Rep::Static),
            _ => None,
        }
    }

    /// The representation of the home holding the value the solve holds in `slot`: a Number a register keeps no
    /// home of its own class for is in its other Number home, which every Number definition writes too.
    pub(super) fn at(&self, slot: Slot) -> Option<Rep> {
        let at = class_of_slot(slot);
        let other = match at {
            INT32 => self.classes[FLOAT64],
            FLOAT64 => self.classes[INT32],
            _ => None,
        };
        self.classes[at].or(other).or_else(|| {
            if self.held { Some(Rep::Static) } else { self.one().or_else(|| self.number()) }
        })
    }

    /// The binary64 home of a register that keeps only Number homes, which holds every value it is defined with.
    fn number(&self) -> Option<Rep> {
        let numbers = [WORD, BYTE].iter().all(|&at| self.classes[at].is_none()) && !self.held;
        numbers.then_some(self.classes[FLOAT64]).flatten()
    }
}

/// A register's variables, one per class of its `Reps`.
pub(super) type Vars = [Option<(Variable, Rep)>; CLASSES];

/// Declares a variable for each home of `reps`.
pub(super) fn declare(builder: &mut Builder<'_>, reps: Reps) -> Vars {
    reps.classes.map(|rep| {
        let rep = rep?;
        machine(rep).map(|ty| (builder.declare_var(ty), rep))
    })
}

fn beside(vars: &Vars, rep: Rep) -> Option<(Variable, Rep)> {
    match rep {
        Rep::Int32 => vars[FLOAT64].or(vars[OPTIONAL]),
        Rep::Float64 => vars[INT32].or(vars[OPTIONAL]),
        Rep::Optional => vars[INT32].or(vars[FLOAT64]),
        Rep::Word => vars[OPTIONAL],
        _ => None,
    }
}

/// Number definitions and absent words may share the optional integer home.
/// A register reused for a static value must leave unrelated variables alone.
pub(super) fn var_for(vars: &Vars, rep: Rep) -> Option<(Variable, Rep)> {
    class(rep).and_then(|at| vars[at]).or_else(|| beside(vars, rep))
}


/// Defines a register's homes `vars` with `value` of representation `rep`: its class's home, and the other Number
/// home beside it (an int32 widened, a binary64 narrowed), so whichever home a later read's slot names holds the value.
/// A narrowed binary64 is read only where the solve proves the value an int32, so the truncation is exact; a copy no
/// read takes is dead code. `Err` names the home a value of another class reaches.
pub(super) fn define(builder: &mut Builder<'_>, vars: &Vars, value: ir::Value, rep: Rep) -> Result<(), Rep> {
    let Some((variable, home)) = var_for(vars, rep) else {
        return Ok(());
    };
    let first = convert(builder, value, rep, home)?;
    builder.def_var(variable, first);
    // The homes kept beside one of a Number: the other Number home, and the int32-or-`undefined` home.
    let numbers = |&(other, rep): &(Variable, Rep)| other != variable && matches!(rep, Rep::Int32 | Rep::Float64 | Rep::Optional);
    let beside = [INT32, FLOAT64, OPTIONAL].map(|at| vars[at].filter(numbers));
    let number = matches!(home, Rep::Int32 | Rep::Float64 | Rep::Optional);
    for (variable, home) in beside.into_iter().flatten().filter(|_| number) {
        let second = convert(builder, value, rep, home)?;
        builder.def_var(variable, second);
    }
    Ok(())
}

/// `value` of representation `rep` as a home of representation `home` keeps it: an int32 widened, a binary64
/// narrowed, either as the int32-or-`undefined` word, that word as a Number, `undefined`'s or `null`'s word as its
/// absent int32. A narrowed value is read only where the solve proves it an int32, so the truncation is exact.
/// `Err` names a home a value of another class reaches.
pub(super) fn convert(builder: &mut Builder<'_>, value: ir::Value, rep: Rep, home: Rep) -> Result<ir::Value, Rep> {
    Ok(match (rep, home) {
        (rep, home) if rep == home => value,
        (Rep::Int32, Rep::Float64) => code::widen(builder, value),
        (Rep::Float64, Rep::Int32) => code::narrow(builder, value),
        (Rep::Int32, Rep::Optional) => code::optional_of_int32(builder, value),
        (Rep::Float64, Rep::Optional) => code::optional_of_number(builder, value),
        (Rep::Optional, Rep::Float64) => code::optional_number(builder, value),
        (Rep::Optional, Rep::Int32) => {
            let number = code::optional_number(builder, value);
            code::narrow(builder, number)
        }
        (Rep::Word, Rep::Optional) => code::optional_of_absent(builder, value),
        (_, home) => return Err(home),
    })
}

/// The machine type of a register of representation `rep` (`None`: no word).
pub(super) fn machine(rep: Rep) -> Option<ir::Type> {
    match rep {
        Rep::Int32 => Some(types::I32),
        Rep::Float64 => Some(types::F64),
        Rep::Byte => Some(types::I8),
        Rep::Word | Rep::Optional => Some(types::I64),
        Rep::Static => None,
    }
}

/// `slot` as a register of representation `rep` holds it: an int32 a binary64 home keeps is that Number.
fn fitted(slot: Slot, rep: Rep) -> Slot {
    match (rep, slot.ty.int_range()) {
        (Rep::Float64, Some(range)) => Slot::of_reals(Reals::of_ints(range)),
        // An int32 is what both its type and its word prove: a branch's refinement may narrow one alone.
        (Rep::Int32, Some(range)) => Slot::of_ints(range.intersect(slot.value.ints).unwrap_or(range)),
        // A Number the solve proved integral within int32 is the int32 its home holds.
        (Rep::Int32, None) => slot.value.reals().int32().map_or(slot, Slot::of_ints),
        _ => slot,
    }
}

/// The registers of the function being defined, before one step.
pub(super) struct Registers<'a> {
    pub(super) locals: &'a mut quench_layers::engine::closed::Locals,
    pub(super) module: &'a super::module::Module<'a>,
    /// Each register's variables, one per class of representation it keeps.
    pub(super) vars: &'a [Vars],
    /// Each register's representations.
    pub(super) reps: &'a [Reps],
    /// The solve's frame before the step.
    pub(super) before: &'a Snapshot,
    /// Why a write found no home for its value, if one did.
    pub(super) refused: Option<String>,
    /// The function's `this`, a record's address, where it takes one.
    pub(super) this: Option<ir::Value>,
    /// The registers this step reads as a wrapping int32 sum's int32 (`staged::demand::Wraps::low`).
    pub(super) wrapped: &'a [bool],
}

impl Registers<'_> {
    /// Whether this step reads `register` as a wrapping sum's int32.
    fn wraps(&self, register: Register) -> bool {
        self.wrapped.get(usize::from(register)).copied().unwrap_or(false)
    }

    /// The home holding `register`'s value before the step: the one its slot's class names.
    fn home(&self, register: Register) -> Option<(Variable, Rep)> {
        let at = usize::from(register);
        if self.wraps(register) {
            return var_for(self.vars.get(at)?, Rep::Int32);
        }
        let rep = self.reps.get(at)?.at(*self.before.slots.get(at)?)?;
        var_for(self.vars.get(at)?, rep)
    }

    /// A read of `register` where the solve proves it holds a value the build holds whole while its home keeps words
    /// of other definitions: `undefined`'s or `null`'s word, or no word (a closure or host object, which its readers
    /// fold by fact). `None` where the register holds no such value here.
    fn held(
        &self,
        builder: &mut Builder<'_>,
        register: Register,
    ) -> Option<Option<(ir::Value, Rep)>> {
        let home = self.fact(register);
        let slot = *self.before.slots.get(usize::from(register))?;
        let constant = slot.value.word.as_constant().is_some();
        let words = |ty: quench_runtime::ValueType| slot.ty == Type::language(ty);
        let objects = Type::language(quench_runtime::ValueType::Object)
            .join(Type::language(quench_runtime::ValueType::Function));
        let mut absent = |absent: Absent| Some(Some((code::absent(builder, absent), Rep::Word)));
        match () {
            _ if constant && words(quench_runtime::ValueType::Undefined) => absent(Absent::Undefined),
            _ if constant && words(quench_runtime::ValueType::Null) => absent(Absent::Null),
            _ if home != Rep::Word && slot.ty != Type::NEVER && slot.ty.is_subtype(objects) => {
                Some(None)
            }
            _ => None,
        }
    }

    /// The word and representation of the program's constant `index`.
    fn constant(
        &self,
        builder: &mut Builder<'_>,
        index: usize,
    ) -> Option<(ir::Value, Rep)> {
        let constant = quench_runtime::staged::Constant::from_pool(self.module.program, index)?;
        if let Some(index) = constant.string_index {
            return Some((self.string_address(builder, index)?, Rep::Word));
        }
        quench_layers::engine::closed::immediate(builder, constant.immediate()?)
    }
}

impl Homes for Registers<'_> {
    fn snapshot(&self) -> Option<&Snapshot> {
        Some(self.before)
    }

    fn string_address(&self, builder: &mut Builder<'_>, index: u32) -> Option<ir::Value> {
        Some(super::module::data_address(builder, self.module.string_data(index as usize)?))
    }

    fn text_contents_equal(&self, builder: &mut Builder<'_>, words: [ir::Value; 2]) -> Option<ir::Value> {
        Some(self.module.call_edge(builder, super::module::Edge::StringsEqual, &words)[0])
    }

    fn proven_type(&self, register: Register) -> Option<Type> {
        self.before.slots.get(usize::from(register)).map(|slot| slot.ty)
    }

    fn int32_home(&self, operand: Operand) -> bool {
        match operand.register_index() {
            Some(reg) => self.reps.get(usize::from(reg)).and_then(Reps::one) == Some(Rep::Int32),
            None => constant_is_int32(self.module.program, operand),
        }
    }

    fn this(&mut self, _builder: &mut Builder<'_>) -> Option<ir::Value> {
        self.this
    }

    fn fact(&self, register: Register) -> Rep {
        self.home(register).map_or(Rep::Static, |(_, rep)| rep)
    }

    fn slot(&self, register: Register) -> Slot {
        // A wrapped sum is the int32 of the exact sum's low 32 bits, which its readers alone read.
        if self.wraps(register) {
            return Slot::of_ints(quench_runtime::typed_ir::IntRange::FULL);
        }
        let rep = self.fact(register);
        match self.before.slots.get(usize::from(register)) {
            Some(&slot) if slot != Slot::UNSET => fitted(slot, rep),
            _ => rep_slot(rep, None),
        }
    }

    fn read(
        &mut self,
        builder: &mut Builder<'_>,
        operand: Operand,
    ) -> Option<(ir::Value, Rep)> {
        match operand.kind()? {
            OperandKind::Register => {
                let register = operand.payload();
                if let Some(held) = self.held(builder, register) {
                    return held;
                }
                let (variable, rep) = self.home(register)?;
                Some((builder.use_var(variable), rep))
            }
            OperandKind::Constant => self.constant(builder, usize::from(operand.payload())),
            _ => None,
        }
    }

    fn write(
        &mut self,
        builder: &mut Builder<'_>,
        register: Register,
        value: ir::Value,
        rep: Rep,
    ) {
        let at = usize::from(register);
        if rep == Rep::Static {
            return;
        }
        let Some(vars) = self.vars.get(at).filter(|vars| var_for(vars, rep).is_some()) else {
            // Constants without a residual home are rematerialized by `held`.
            if !self.reps.get(at).is_some_and(|reps| reps.held) {
                self.refused = Some(format!("register {register} has no home for a {rep:?}"));
            }
            return;
        };
        if let Err(home) = define(builder, vars, value, rep) {
            self.refused = Some(format!("register {register} holds {home:?}, written {rep:?}"));
        }
    }

    fn copy(
        &mut self,
        builder: &mut Builder<'_>,
        destination: Register,
        source: Register,
    ) -> Option<ir::Value> {
        let (value, rep) = self.read(builder, Operand::register(source))?;
        self.write(builder, destination, value, rep);
        Some(value)
    }

    fn locals(&mut self) -> Option<&mut quench_layers::engine::closed::Locals> {
        Some(self.locals)
    }

    fn register_count(&self) -> usize {
        self.vars.len()
    }

    fn grow(
        &mut self,
        _builder: &mut Builder<'_>,
        _grow: quench_layers::engine::closed::ElementGrow,
        _word: ir::Value,
    ) {
        self.refused = Some("a growing array".into());
    }

    fn grown_values(
        &mut self,
        builder: &mut Builder<'_>,
        _register: Register,
    ) -> ir::Value {
        self.refused = Some("a growing array".into());
        code::constant(builder, types::I64, 0)
    }
}

/// Whether the program's constant `operand` is an int32 (not `-0`).
pub(super) fn constant_is_int32(program: &ResidualProgram, operand: Operand) -> bool {
    operand.constant_index()
        .and_then(|index| quench_runtime::staged::Constant::from_pool(program, usize::from(index)))
        .and_then(|constant| constant.immediate()?.number_int32())
        .is_some()
}
