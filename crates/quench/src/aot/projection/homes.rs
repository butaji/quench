//! A closed function's registers as the closed frame's homes (`closed::Homes`): each a variable in the one
//! representation the solve's facts name over the whole function (`reps`), read with the solve's slot before the
//! step (so the rows fold every guard the facts decide), written in that representation.
use quench_layers::engine::closed::{Homes, Rep, rep_slot};
use quench_layers::engine::closed_code::frontend::{FunctionBuilder, Variable};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{Operand, OperandKind, Register};
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::typed_ir::{Reals, Type};

/// The representation the solve proves of a value it holds in `slot`: `None` where no path defines it (unset),
/// `Err` where no one word holds every value it may be.
pub(super) fn rep_of(stage: &Abstract, slot: Slot) -> Result<Option<Rep>, String> {
    if slot == Slot::UNSET {
        return Ok(None);
    }
    if closure(stage, slot).is_some() {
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
    Err(format!("a value of type {:?} no one word holds", slot.ty))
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
        (Some(Rep::Int32 | Rep::Float64), Some(Rep::Int32 | Rep::Float64)) => Some(Rep::Float64),
        (Some(a), Some(b)) => return Err(format!("a register holds both {a:?} and {b:?}")),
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
        // A Number the solve proved integral within int32 is the int32 its home holds.
        (Rep::Int32, None) => slot.value.reals().int32().map_or(slot, Slot::of_ints),
        _ => slot,
    }
}

/// The registers of the function being defined, before one step.
pub(super) struct Registers<'a> {
    pub(super) program: &'a ResidualProgram,
    /// Each register's variable and representation (`None`: never defined, or held whole by the build).
    pub(super) vars: &'a [Option<(Variable, Rep)>],
    /// Each register's representation (`Rep::Static`: a value the build holds whole, which no variable keeps).
    pub(super) reps: &'a [Option<Rep>],
    /// The solve's frame before the step.
    pub(super) before: &'a AbstractFrame,
    /// Why a write found no home for its value, if one did.
    pub(super) refused: Option<String>,
}

impl Registers<'_> {
    fn home(&self, register: Register) -> Option<(Variable, Rep)> {
        self.vars.get(usize::from(register)).copied().flatten()
    }

    /// The word and representation of the program's constant `index`.
    fn constant(
        &self,
        builder: &mut FunctionBuilder<'_>,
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
            return Some((code::constant(builder, types::I64, 0), Rep::Word));
        }
        value.is_undefined().then(|| {
            (
                code::constant(builder, types::I64, code::UNDEFINED_WORD as i64),
                Rep::Word,
            )
        })
    }
}

impl Homes for Registers<'_> {
    fn fact(&self, register: Register) -> Rep {
        self.home(register).map_or(Rep::Static, |(_, rep)| rep)
    }

    fn slot(&self, register: Register) -> Slot {
        let rep = self.fact(register);
        match self.before.slots.get(usize::from(register)) {
            Some(&slot) if slot != Slot::UNSET => fitted(slot, rep),
            _ => rep_slot(rep, None),
        }
    }

    fn read(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        operand: Operand,
    ) -> Option<(ir::Value, Rep)> {
        match operand.kind()? {
            OperandKind::Register => {
                let (variable, rep) = self.home(operand.payload())?;
                Some((builder.use_var(variable), rep))
            }
            OperandKind::Constant => self.constant(builder, usize::from(operand.payload())),
            _ => None,
        }
    }

    fn write(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        register: Register,
        value: ir::Value,
        rep: Rep,
    ) {
        let Some((variable, home)) = self.home(register) else {
            let held = self.reps.get(usize::from(register)) == Some(&Some(Rep::Static));
            if rep != Rep::Static && !held {
                self.refused = Some(format!("register {register} has no home for a {rep:?}"));
            }
            return;
        };
        let value = match (rep, home) {
            (rep, home) if rep == home => value,
            (Rep::Int32, Rep::Float64) => code::widen(builder, value),
            (rep, home) => {
                self.refused = Some(format!(
                    "register {register} holds {home:?}, written {rep:?}"
                ));
                return;
            }
        };
        builder.def_var(variable, value);
    }

    fn copy(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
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
        _builder: &mut FunctionBuilder<'_>,
        _grow: quench_layers::engine::closed::ElementGrow,
        _word: ir::Value,
    ) {
        self.refused = Some("a growing array".into());
    }

    fn grown_values(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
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
