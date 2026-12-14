//! A closed function's registers as the closed frame's homes (`closed::Homes`): each a variable per class of
//! representation the solve's facts name for it over the whole function (`Reps`: a register the bytecode reuses for
//! a Number here and a string there keeps both), read with the solve's slot before the step (so the rows fold every
//! guard the facts decide, and the slot's class picks the home), written in the home of the value's class.
use quench_layers::engine::closed::{Homes, Rep, rep_slot};
use quench_layers::engine::closed_code::frontend::{Builder, Variable};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{Operand, OperandKind, Register};
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::closed_numbers::Absent;
use quench_runtime::typed_ir::{Reals, Type};

/// The representation the solve proves of a value it holds in `slot`: `None` where no path defines it (unset),
/// `Err` where no one word holds every value it may be.
pub(super) fn rep_of(stage: &Abstract, slot: Slot) -> Result<Option<Rep>, String> {
    if slot == Slot::UNSET {
        return Ok(None);
    }
    if closure(stage, slot).is_some() || host(stage, slot).is_some() || stage.realm_held(slot) {
        return Ok(Some(Rep::Static));
    }
    let integral = slot.ty.is_subtype(Type::NUMBER) && slot.value.reals().int32().is_some();
    if slot.ty.int_range().is_some() || integral {
        return Ok(Some(Rep::Int32));
    }
    if slot.ty.is_subtype(Type::NUMBER) {
        return Ok(Some(Rep::Float64));
    }
    if slot
        .ty
        .is_subtype(Type::language(quench_runtime::ValueType::Boolean))
    {
        return Ok(Some(Rep::Byte));
    }
    if slot.value.word.as_constant().is_some() || slot.ty.body_index().is_some() {
        return Ok(Some(Rep::Static));
    }
    // An int32 or `undefined` is the int32-or-absent word: the Numbers a slot may be are those of its Number side.
    if slot.ty == optional() && slot.value.reals().int32().is_some() {
        return Ok(Some(Rep::Optional));
    }
    // An object of the program's sites is its record's address; `null` and `undefined` are words below every one.
    let objects = [
        quench_runtime::ValueType::Object,
        quench_runtime::ValueType::Undefined,
        quench_runtime::ValueType::Null,
    ]
    .map(Type::language)
    .into_iter()
    .fold(Type::NEVER, Type::join);
    if slot.ty != Type::NEVER && slot.ty.is_subtype(objects) && !stage.sites(slot.value).is_empty() {
        return Ok(Some(Rep::Word));
    }
    // A string is its string value's word (`replay_support::text`), as `undefined` and `null` are words too.
    let texts = [
        quench_runtime::ValueType::String,
        quench_runtime::ValueType::Undefined,
        quench_runtime::ValueType::Null,
    ]
    .map(Type::language)
    .into_iter()
    .fold(Type::NEVER, Type::join);
    if slot.ty != Type::NEVER && slot.ty.is_subtype(texts) {
        return Ok(Some(Rep::Word));
    }
    Err(format!("a value of type {:?} no one word holds", slot.ty))
}

/// The type of a Number or `undefined`, which an int32-or-absent word holds where its Numbers are int32s.
fn optional() -> Type {
    Type::NUMBER.join(Type::language(quench_runtime::ValueType::Undefined))
}

/// The one host object a value names where the solve proves it one (`abstract_host`): the host holds it, so no word
/// carries it, and the reads of it are the support object's edges.
pub(super) fn host(
    stage: &Abstract,
    slot: Slot,
) -> Option<quench_runtime::staged::abstract_host::HostObject> {
    let sites = stage.sites(slot.value);
    let first = stage.host(*sites.first()?)?;
    sites
        .iter()
        .all(|&site| stage.host(site) == Some(first))
        .then_some(first)
}

/// The one function a value names where the solve proves it a closure of one function alone: the build holds it
/// whole (its environment is the program's own), so no word carries it.
pub(super) fn closure(stage: &Abstract, slot: Slot) -> Option<u32> {
    let mut functions = stage
        .sites(slot.value)
        .iter()
        .map(|&site| match stage.allocation(site) {
            quench_runtime::staged::Allocation::Closure { function } => Some(function),
            _ => None,
        });
    let first = functions.next()??;
    functions
        .all(|function| function == Some(first))
        .then_some(first)
}

/// The representation holding both `a` and `b`: an int32 widens to a binary64; a value the build holds whole
/// joins only another.
pub(super) fn join(a: Option<Rep>, b: Option<Rep>) -> Result<Option<Rep>, String> {
    Ok(match (a, b) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) if a == b => Some(a),
        // A value the build holds whole is never written (`Homes::write` skips it) and every read of it folds by
        // its fact where it is read (`Registers::held`), so a register that also holds words elsewhere keeps their
        // home.
        (Some(Rep::Static), other) | (other, Some(Rep::Static)) => other,
        (Some(Rep::Int32 | Rep::Float64), Some(Rep::Int32 | Rep::Float64)) => Some(Rep::Float64),
        // An int32 is an int32-or-`undefined` too.
        (Some(Rep::Int32 | Rep::Optional), Some(Rep::Int32 | Rep::Optional)) => Some(Rep::Optional),
        (Some(a), Some(b)) => return Err(format!("a register holds both {a:?} and {b:?}")),
    })
}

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

/// Whether the solve proves the value it holds in `slot` an int32, the proof `rep_of` takes.
pub(super) fn int32_slot(slot: Slot) -> bool {
    let number = slot.ty != Type::NEVER && slot.ty.is_subtype(Type::NUMBER);
    number && (slot.ty.int_range().is_some() || slot.value.reals().int32().is_some())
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
        self.one().or_else(|| self.classes[at].or(other)).or_else(|| self.number())
    }

    /// The binary64 home of a register that keeps only Number homes, which holds every value it is defined with.
    fn number(&self) -> Option<Rep> {
        let numbers = [WORD, BYTE].iter().all(|&at| self.classes[at].is_none()) && !self.held;
        numbers.then_some(self.classes[FLOAT64]).flatten()
    }

    /// Whether some home of the register keeps `rep`.
    pub(super) fn keeps(&self, rep: Rep) -> bool {
        self.classes.contains(&Some(rep)) || (rep == Rep::Static && self.one() == Some(Rep::Static))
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

/// The variable of `vars` that keeps a value of representation `rep`: its class's, a Number's other Number home, or
/// the register's only one.
pub(super) fn var_for(vars: &Vars, rep: Rep) -> Option<(Variable, Rep)> {
    own_var(vars, rep).or_else(|| {
        let mut kept = vars.iter().flatten();
        match (kept.next(), kept.next()) {
            (Some(&only), None) => Some(only),
            _ => None,
        }
    })
}

/// The home of `rep`'s own class among `vars`, or the other Number home for a Number.
fn own_var(vars: &Vars, rep: Rep) -> Option<(Variable, Rep)> {
    let other = match rep {
        Rep::Int32 => vars[FLOAT64],
        Rep::Float64 => vars[INT32],
        _ => None,
    };
    class(rep).and_then(|at| vars[at]).or(other)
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
fn convert(builder: &mut Builder<'_>, value: ir::Value, rep: Rep, home: Rep) -> Result<ir::Value, Rep> {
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
    pub(super) program: &'a ResidualProgram,
    /// Each register's variables, one per class of representation it keeps.
    pub(super) vars: &'a [Vars],
    /// Each register's representations.
    pub(super) reps: &'a [Reps],
    /// The solve's frame before the step.
    pub(super) before: &'a AbstractFrame,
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
        let (_, home) = self.home(register)?;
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
        let constant = super::module::constant_at(self.program, index)?;
        let value = constant.value;
        if let Some(number) = value.as_number() {
            let int = number as i32;
            if f64::from(int) == number && !(number == 0.0 && number.is_sign_negative()) {
                return Some((
                    code::constant(builder, types::I32, i64::from(int)),
                    Rep::Int32,
                ));
            }
            return Some((code::number(builder, number), Rep::Float64));
        }
        if let Some(boolean) = value.as_bool() {
            return Some((
                code::constant(builder, types::I8, i64::from(boolean)),
                Rep::Byte,
            ));
        }
        if value.is_null() {
            return Some((code::absent(builder, Absent::Null), Rep::Word));
        }
        value.is_undefined().then(|| (code::absent(builder, Absent::Undefined), Rep::Word))
    }
}

impl Homes for Registers<'_> {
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
            // A definition of a value the build holds whole (`undefined` beside int32 definitions) keeps no word where no
        // home of its class exists: its readers fold it by fact (`held`).
        let homeless = class(rep).is_some() && self.vars.get(at).is_some_and(|vars| own_var(vars, rep).is_none());
        if homeless && self.reps.get(at).is_some_and(|reps| reps.held) {
            return;
        }
        let Some(vars) = self.vars.get(at).filter(|vars| var_for(vars, rep).is_some()) else {
            let held = self.reps.get(at).is_some_and(|reps| reps.one() == Some(Rep::Static));
            if rep != Rep::Static && !held {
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
    if operand.kind() != Some(OperandKind::Constant) {
        return false;
    }
    super::module::constant_at(program, usize::from(operand.payload()))
        .and_then(|constant| constant.value.as_number())
        .is_some_and(|number| {
            f64::from(number as i32) == number && !(number == 0.0 && number.is_sign_negative())
        })
}
