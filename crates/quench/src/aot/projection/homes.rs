//! A closed function's registers as the closed frame's homes (`closed::Homes`): each a variable per class of
//! representation the solve's facts name for it over the whole function (`Reps`: a register the bytecode reuses for
//! a Number here and a string there keeps both), read with the solve's slot before the step (so the rows fold every
//! guard the facts decide, and the slot's class picks the home), written in the home of the value's class.
use quench_layers::engine::closed::{Homes, Rep, fit_of};
use quench_layers::engine::closed_code::{Builder, Variable};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{Operand, OperandKind, Register};
use quench_runtime::staged::proofs::{Fit, HeldClass, RegisterFacts, RepResult, RowFacts};

use quench_edge::TryJoin;
use quench_layers::engine::closed::convert;
use quench_runtime::staged::proofs::join_reps;
use super::refusal::Missing;

/// The closed layer's representation of the solver's proof of a value (`Proofs::rep_at` and its siblings), or the
/// refusal the solver gave it. The closed layer's `Rep` is the solver's `Rep`, so the proof is the representation.
pub(super) fn proven_rep(proof: RepResult) -> Result<Option<Rep>, Missing> {
    proof.map_err(|why| Missing::Representation(why.to_string()))
}

/// The classes of representation one register may need a home in: an int32, a binary64, a word, a byte, a
/// Number-or-`undefined`. A register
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
/// The class of a Number-or-`undefined`, kept beside the Number homes: an int32-or-absent word (`Rep::Optional`), or
/// a Number-or-undefined binary64 (`Rep::MaybeNumber`) where some definition's Number side is no int32 (their join).
const OPTIONAL: usize = 4;

fn class(rep: Rep) -> Option<usize> {
    match rep {
        Rep::Int32 => Some(INT32),
        Rep::Float64 => Some(FLOAT64),
        Rep::Word | Rep::MaybeByte => Some(WORD),
        Rep::Optional | Rep::MaybeNumber => Some(OPTIONAL),
        Rep::Byte => Some(BYTE),
        // A tagged Number is a `Value` word, held in the word class beside the objects' words (`machine`: I64).
        Rep::Tagged => Some(WORD),
        Rep::Static => None,
    }
}

/// The home class a register's value of class `class` is kept in.
fn class_index(class: HeldClass) -> usize {
    match class {
        HeldClass::Int32 => INT32,
        HeldClass::Float64 => FLOAT64,
        HeldClass::Byte => BYTE,
        HeldClass::Optional => OPTIONAL,
        HeldClass::MaybeByte => WORD,
        HeldClass::Word => WORD,
        HeldClass::Tagged => WORD,
    }
}

/// A register's representations over a function: one per class its definitions need, and whether some definition
/// is a value the build holds whole (which no home keeps).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Reps {
    classes: [Option<Rep>; CLASSES],
    held: bool,
}

/// The representations of one definition: the join is per class (`join_reps`), and a value the build holds whole joins
/// into `held`. The shared fixpoint (`repr::fixpoint`) settles a register's `Reps` from its writers.
impl TryJoin for Reps {
    type Refusal = Missing;

    fn try_join(self, other: Self) -> Result<Self, Missing> {
        let mut classes = [None; CLASSES];
        for (at, slot) in classes.iter_mut().enumerate() {
            *slot = join_reps(self.classes[at], other.classes[at]).map_err(Missing::Representation)?;
        }
        // A boolean that is also a boolean-or-absent word keeps only that word's home: its byte definitions are
        // converted into it (`define`), so no byte home is left to go stale beside it.
        if classes[WORD] == Some(Rep::MaybeByte) {
            classes[BYTE] = None;
        }
        Ok(Self { classes, held: self.held || other.held })
    }
}

impl Reps {
    /// The representations of a definition of representation `rep`.
    pub(super) fn of(rep: Rep) -> Self {
        let mut reps = Self::default();
        match class(rep) {
            Some(at) => reps.classes[at] = Some(rep),
            None => reps.held = true,
        }
        reps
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

    /// The representation of the home holding a value of class `class`: a Number a register keeps no home of its own
    /// class for is in its other Number home, which every Number definition writes too.
    pub(super) fn at(&self, class: HeldClass) -> Option<Rep> {
        let at = class_index(class);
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

/// Fallback read order is also the order of secondary writes. Every
/// numeric definition must populate every declared numeric home.
fn numeric_homes(rep: Rep) -> &'static [usize] {
    match rep {
        Rep::Int32 | Rep::Float64 | Rep::Optional | Rep::MaybeNumber => &[INT32, FLOAT64, OPTIONAL],
        Rep::Word | Rep::Byte | Rep::MaybeByte | Rep::Static | Rep::Tagged => &[],
    }
}

/// Absent words may share the optional integer home. Other nonnumeric
/// definitions never touch a register's numeric variables.
pub(super) fn var_for(vars: &Vars, rep: Rep) -> Option<(Variable, Rep)> {
    vars[class(rep)?].or_else(|| match rep {
        Rep::Word => vars[OPTIONAL],
        // A boolean's byte in a register whose home is its boolean-or-absent word: converted into that word.
        Rep::Byte => vars[WORD],
        // A Number a register keeps no Number home for is written into its tagged word, where it keeps one.
        Rep::Int32 | Rep::Float64 => numeric_homes(rep).iter().find_map(|&at| vars[at]).or_else(|| tagged_home(vars)),
        _ => numeric_homes(rep).iter().find_map(|&at| vars[at]),
    })
}

/// The tagged-word home of a register, where it keeps one (`Rep::Tagged`).
fn tagged_home(vars: &Vars) -> Option<(Variable, Rep)> {
    vars[WORD].filter(|&(_, rep)| rep == Rep::Tagged)
}

/// Return the primary variable, if present, or the first incompatible home.
pub(super) fn define(
    builder: &mut Builder<'_>,
    vars: &Vars,
    value: ir::Value,
    rep: Rep,
) -> Result<Option<Variable>, Rep> {
    let Some((variable, home)) = var_for(vars, rep) else {
        return Ok(None);
    };
    let first = convert(builder, value, rep, home)?;
    builder.def_var(variable, first);
    // An absent word has no numeric payload to propagate.
    for &at in numeric_homes(rep) {
        if let Some((other, target)) = vars[at].filter(|&(other, _)| other != variable) {
            let converted = convert(builder, value, rep, target)?;
            builder.def_var(other, converted);
        }
    }
    // A Number a register also keeps tagged is written into its tagged word too, so each reader of either home sees it.
    let numeric = matches!(rep, Rep::Int32 | Rep::Float64);
    if let Some((other, target)) = tagged_home(vars).filter(|&(other, _)| numeric && other != variable) {
        let converted = convert(builder, value, rep, target)?;
        builder.def_var(other, converted);
    }
    Ok(Some(variable))
}

/// The machine type of a register of representation `rep` (`None`: no word).
pub(super) fn machine(rep: Rep) -> Option<ir::Type> {
    match rep {
        Rep::Int32 => Some(types::I32),
        Rep::Float64 | Rep::MaybeNumber => Some(types::F64),
        Rep::Byte => Some(types::I8),
        Rep::Word | Rep::Optional | Rep::MaybeByte | Rep::Tagged => Some(types::I64),
        Rep::Static => None,
    }
}

/// The registers of the function being defined, before one step.
pub(super) struct Registers<'a> {
    pub(super) locals: &'a mut quench_layers::engine::closed::Locals,
    pub(super) module: &'a super::module::Unit<'a>,
    /// The global function whose rows these are (`Proofs::source_of`): its file's constants decode them.
    pub(super) source: u32,
    /// The solve's function and row this step defines, which key every sealed answer about its registers.
    pub(super) at: (u32, usize),
    /// Each register's variables, one per class of representation it keeps.
    pub(super) vars: &'a [Vars],
    /// Each register's representations.
    pub(super) reps: &'a [Reps],
    /// The solve's decided facts of the row before the step.
    pub(super) before: &'a RowFacts<'a>,
    /// Why a write found no home for its value, if one did.
    pub(super) refused: Option<Missing>,
    /// The function's `this`, a record's address, where it takes one.
    pub(super) this: Option<ir::Value>,
    /// The function's low-bit proof at this step, absent on edges.
    pub(super) wrapped: Option<quench_runtime::staged::demand::LowReads<'a>>,
}

impl Registers<'_> {
    /// Whether this step reads `register` as a wrapping sum's int32.
    fn wraps(&self, register: Register) -> bool {
        self.wrapped.as_ref().is_some_and(|reads| reads.reads_low(register))
    }

    /// The home holding `register`'s value before the step: the one its slot's class names.
    fn facts(&self, register: Register) -> RegisterFacts {
        let (function, pc) = self.at;
        self.module.world.proven(|proofs| proofs.register_facts(function, pc, register))
    }

    fn home(&self, register: Register, facts: &RegisterFacts) -> Option<(Variable, Rep)> {
        let at = register.index();
        if self.wraps(register) {
            return var_for(self.vars.get(at)?, Rep::Int32);
        }
        let rep = self.reps.get(at)?.at(facts.class()?)?;
        if rep == Rep::Word && facts.unproven() {
            return None;
        }
        var_for(self.vars.get(at)?, rep)
    }

    /// The representation of `register`'s home, given its `facts`: `Static` where it has none.
    /// The word and representation of the constant `index` of the function's own file.
    fn constant(
        &self,
        builder: &mut Builder<'_>,
        index: usize,
    ) -> Option<(ir::Value, Rep)> {
        let set = self.module.set;
        if let Some(text) = set.text(set.file(self.source), index) {
            return Some((self.string_address(builder, text)?, Rep::Word));
        }
        let (program, _) = set.function(self.source);
        let constant = quench_runtime::staged::Constant::from_pool(program, index)?;
        quench_layers::engine::closed::immediate(builder, constant.immediate()?)
    }
}

impl Homes for Registers<'_> {
    fn row(&self) -> Option<&RowFacts<'_>> {
        Some(self.before)
    }

    fn string_address(
        &self,
        builder: &mut Builder<'_>,
        text: quench_facts::ids::TextId,
    ) -> Option<ir::Value> {
        Some(super::module::data_address(builder, self.module.string_data(text)?))
    }

    fn text_contents_equal(&self, builder: &mut Builder<'_>, words: [ir::Value; 2]) -> Option<ir::Value> {
        Some(self.module.image.call_edge(builder, super::module::Edge::StringsEqual, &words)[0])
    }

    fn int32_home(&self, operand: Operand) -> bool {
        match operand.register_index() {
            Some(reg) => self.reps.get(reg.index()).and_then(Reps::one) == Some(Rep::Int32),
            None => constant_is_int32(self.module.set.function(self.source).0, operand),
        }
    }

    fn this(&mut self, _builder: &mut Builder<'_>) -> Option<ir::Value> {
        self.this
    }

    fn checked_argument(&self, arguments: quench_runtime::staged::Arguments, index: u16) -> Option<(Register, Rep)> {
        let (program, _) = self.module.set.function(self.source);
        let register = arguments.registers(&program.method_arguments).nth(usize::from(index))?;
        let (function, pc) = self.at;
        let rep = self.module.world.proven(|proofs| proofs.rep_at(function, pc, register)).ok()??;
        Some((register, rep))
    }

    fn call_registers(&self, arguments: quench_runtime::staged::Arguments) -> Option<Vec<Register>> {
        let (program, _) = self.module.set.function(self.source);
        Some(arguments.registers(&program.method_arguments).collect())
    }

    fn text_held(&self, register: Register) -> bool {
        let (function, pc) = self.at;
        self.module.world.proven(|proofs| proofs.text_at(function, pc, register))
    }

    fn fact(&self, register: Register) -> Rep {
        self.home(register, &self.facts(register)).map_or(Rep::Static, |(_, rep)| rep)
    }

    fn fit(&self, register: Register) -> Fit {
        // A wrapped sum is the int32 of the exact sum's low 32 bits, which its readers alone read.
        if self.wraps(register) { Fit::Wrapped } else { fit_of(self.fact(register)) }
    }

    fn read(
        &mut self,
        builder: &mut Builder<'_>,
        operand: Operand,
    ) -> Option<(ir::Value, Rep)> {
        match operand.kind()? {
            OperandKind::Register => {
                let register = operand.register_index()?;
                let facts = self.facts(register);
                if let Some(absent) = facts.absent() {
                    return Some((code::absent(builder, absent), Rep::Word));
                }
                let (variable, rep) = self.home(register, &facts)?;
                if rep != Rep::Word && facts.object() {
                    return None;
                }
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
        let at = register.index();
        if rep == Rep::Static {
            return;
        }
        match self.vars.get(at).map_or(Ok(None), |vars| define(builder, vars, value, rep)) {
            Ok(Some(_)) => {}
            // Constants without a residual home are rematerialized by `held`.
            Ok(None) if self.reps.get(at).is_some_and(|reps| reps.held) => {}
            Ok(None) => self.refused = Some(Missing::NoHome { register, rep }),
            Err(held) => self.refused = Some(Missing::HomeClash { register, held, rep }),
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
        self.refused = Some(Missing::GrowingArray);
    }

    fn grown_values(
        &mut self,
        builder: &mut Builder<'_>,
        _register: Register,
    ) -> ir::Value {
        self.refused = Some(Missing::GrowingArray);
        code::constant(builder, types::I64, 0)
    }
}

/// Whether the program's constant `operand` has int32 storage.
pub(super) fn constant_is_int32(program: &ResidualProgram, operand: Operand) -> bool {
    operand.constant_index()
        .and_then(|index| quench_runtime::staged::Constant::from_pool(program, usize::from(index)))
        .and_then(|constant| constant.immediate()?.as_int())
        .is_some()
}
