//! Constructions whose object can live in their function's frame: no register that may hold it lets it reach anything
//! else, and none still holds it when the construction runs again. Per site, a forward may-analysis from the
//! construction tracks the registers that may hold its latest object (`fresh`), an object that may hold it in a field
//! (`holders`), or an earlier one of either (`stale`): a copy makes its destination what its source is, any other write
//! ends a holding. The object may only be copied, read a named field of, have a named field stored to (of a value the
//! walk does not follow), be stored to a field of a holder, or be passed where the callee confines it (`param_escape`):
//! the callee's frame lies within this one's. A construction it is passed to, whose constructor stores it into `this`,
//! makes a holder; a holder may be copied, read a field of (which may be the object), have a field stored to, or be
//! passed where the callee confines it with what its fields hold. A stale register may not be read at all, since the
//! frame keeps one object per site, which the next construction overwrites. The object is then reachable only through
//! the frame while its function runs (allocation sinking: Kotzmann and Mössenböck, VEE 2005; argument escape: Choi et
//! al., OOPSLA 1999; objects within objects as in partial escape analysis: Stadler, Würthinger and Mössenböck, CGO
//! 2014), and Cranelift forwards its fields from the stores to the reads.
//!
//! The same walk follows a function's own parameter or `this` (`Origin`), which is how `param_escape` proves a callee
//! confines one.
use super::kinds::Val;
use quench_layers::engine::closed_code::ir;
use quench_runtime::bytecode::{
    for_each_instruction_successor, unfold, ControlFlowLayout, FieldBase, FieldLookup, Register,
    Traits, ValueStep, WideInstruction,
};
use quench_runtime::staged::meaning::performed;
use quench_runtime::staged::meaning_facts::copied_register;
use quench_runtime::staged::meaning_residual::{
    is_get_field_opcode, is_set_field_opcode,
};

/// The registers that may hold the followed object (`fresh`), an object holding it in a field (`holders`), or an earlier
/// one of either (`stale`) at a pc.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Holders {
    pub(super) fresh: Vec<Register>,
    pub(super) holders: Vec<Register>,
    stale: Vec<Register>,
}

impl Holders {
    fn joined(&self, other: &Self) -> Self {
        let union = |a: &[Register], b: &[Register]| {
            let mut all: Vec<Register> = a.iter().chain(b).copied().collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        Self {
            fresh: union(&self.fresh, &other.fresh),
            holders: union(&self.holders, &other.holders),
            stale: union(&self.stale, &other.stale),
        }
    }

    /// Ends every holding of `register`.
    fn forget(&mut self, register: Register) {
        self.fresh.retain(|held| *held != register);
        self.holders.retain(|held| *held != register);
        self.stale.retain(|held| *held != register);
    }

    /// Whether the walk follows `register`.
    pub(super) fn follows(&self, register: Register) -> bool {
        self.fresh.contains(&register) || self.holders.contains(&register)
    }
}

/// What a walk's origin is: the followed object, or an object holding it in a field.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Role {
    Object,
    Holder,
}

/// Where the values a walk follows come from: a construction site's object, a function's `this` (each `LoadThis`
/// result), or the value its parameter's home register holds at entry. `into_this` makes `this` a holder: its field
/// stores may take the object, as a constructor's that stores its parameter into its object.
#[derive(Clone, Copy)]
pub(super) enum Origin {
    Site(usize),
    This(Role),
    Parameter(Register, Role),
}

/// A walk: its origin, and whether `this` holds the object (`Origin`).
#[derive(Clone, Copy)]
pub(super) struct Walk {
    pub(super) origin: Origin,
    pub(super) into_this: bool,
}

impl Walk {
    fn this_holds(self) -> bool {
        self.into_this || matches!(self.origin, Origin::This(Role::Holder))
    }
}

/// What a walk asks of the function's solve: whether the call at a pc keeps what it passes of the followed registers
/// (`param_escape::call_confines`: `None` where it lets one out, else whether its result holds the object), a register's
/// kind on entry to a pc (`param_escape::kind_at`), and whether it reaches a pc.
pub(super) struct Asks<'c> {
    pub(super) calls: &'c dyn Fn(usize, WideInstruction, &Holders) -> Option<bool>,
    pub(super) kind: &'c dyn Fn(usize, Register) -> Option<Val>,
    /// Whether the solve reaches a pc: an unreached instruction never runs.
    pub(super) reached: &'c dyn Fn(usize) -> bool,
}

/// Whether no register the walk follows from `walk`'s origin in `code` lets the object out (module docs).
pub(super) fn confines(code: &[WideInstruction], walk: Walk, asks: &Asks<'_>) -> bool {
    let Some((start, first)) = seed(code, walk) else {
        return true;
    };
    let mut entered: Vec<Option<Holders>> = vec![None; code.len()];
    entered[start] = Some(first);
    let mut work = vec![start];
    while let Some(pc) = work.pop() {
        if !(asks.reached)(pc) {
            continue;
        }
        let held = entered[pc].clone().unwrap_or_default();
        let Some(after) = step((code[pc], pc), walk, held, asks) else {
            return false;
        };
        for_each_instruction_successor(pc, code[pc], |target| {
            if let Some(entry) = entered.get_mut(target) {
                let joined = entry
                    .as_ref()
                    .map_or_else(|| after.clone(), |entry| entry.joined(&after));
                if entry.as_ref() != Some(&joined) {
                    *entry = Some(joined);
                    work.push(target);
                }
            }
        });
    }
    true
}

/// Where a walk starts and what it follows there: a site's pc, or a function's entry with its parameter's home.
fn seed(code: &[WideInstruction], walk: Walk) -> Option<(usize, Holders)> {
    let mut first = Holders::default();
    let start = match walk.origin {
        Origin::Site(site) => site,
        Origin::This(_) => 0,
        Origin::Parameter(home, Role::Object) => {
            first.fresh.push(home);
            0
        }
        Origin::Parameter(home, Role::Holder) => {
            first.holders.push(home);
            0
        }
    };
    (start < code.len()).then_some((start, first))
}

/// What an instruction makes of its result: the followed object, a holder of it, or neither.
#[derive(Clone, Copy, PartialEq)]
enum Made {
    Nothing,
    Object,
    Holder,
}

/// The registers followed after `instruction` at `pc`, or `None` where it lets the object out or reads a stale register.
fn step(
    (instruction, pc): (WideInstruction, usize),
    walk: Walk,
    mut held: Holders,
    asks: &Asks<'_>,
) -> Option<Holders> {
    // An instruction that returns its result reads what its plain form reads.
    let (plain, returns) = instruction.split_return();
    let at_site = matches!(walk.origin, Origin::Site(site) if site == pc);
    let mut made = read((plain, pc), walk, &held, asks, at_site)?;
    for written in instruction.written_registers() {
        held.forget(written);
    }
    if at_site {
        held.stale.append(&mut held.fresh);
        held.stale.append(&mut held.holders);
        made = Made::Object;
    } else if made == Made::Object
        && (asks.kind)(pc + 1, instruction.result_register())
            .is_some_and(|kind| kind.holds_no_object())
    {
        // A value read that holds no object (a number field of a holder) is not followed.
        made = Made::Nothing;
    }
    // A followed value an instruction returns as it computes leaves the frame.
    if made != Made::Nothing && returns {
        return None;
    }
    match made {
        Made::Nothing => {}
        Made::Object => held.fresh.push(instruction.result_register()),
        Made::Holder => held.holders.push(instruction.result_register()),
    }
    Some(held)
}

/// What `instruction` at `pc` makes of the registers it reads: `None` where it reads a stale one, or lets a followed one
/// out; a `this` read and a field read through `this` make what `made_by_this` says.
fn read(
    (instruction, pc): (WideInstruction, usize),
    walk: Walk,
    held: &Holders,
    asks: &Asks<'_>,
    at_site: bool,
) -> Option<Made> {
    let reads = unfold::read_registers(instruction).ok()?;
    if reads.iter().any(|register| held.stale.contains(register)) {
        return None;
    }
    if !reads.iter().any(|register| held.follows(*register)) {
        return Some(made_by_this(instruction, walk).unwrap_or(Made::Nothing));
    }
    // The site's next object, in the one slot of the site, may not take what held its last.
    if at_site {
        return None;
    }
    kept(instruction, held, walk)
        .or_else(|| identity_test(instruction, held, &|register| (asks.kind)(pc, register)))
        .or_else(|| {
            (asks.calls)(pc, instruction, held).map(|holds| {
                if holds {
                    Made::Holder
                } else {
                    Made::Nothing
                }
            })
        })
}

/// The base of a named field read (`FieldBase::THIS` or a register's).
fn read_base(instruction: WideInstruction) -> Option<FieldBase> {
    if !is_get_field_opcode(instruction) {
        return None;
    }
    match instruction.field_lookup()? {
        FieldLookup::Atom { base, .. } => Some(base),
        _ => None,
    }
}

/// What a `this` read makes: the object or a holder (`Origin::This`, `Walk::into_this`), and a field read through
/// `this` where `this` holds the object; `None` for any other instruction.
fn made_by_this(instruction: WideInstruction, walk: Walk) -> Option<Made> {
    if instruction.op().traits().has(Traits::THIS_LEAF) {
        return match walk.origin {
            Origin::This(Role::Object) => Some(Made::Object),
            _ if walk.this_holds() => Some(Made::Holder),
            _ => None,
        };
    }
    (read_base(instruction) == Some(FieldBase::THIS) && walk.this_holds()).then_some(Made::Object)
}

/// `Made::Nothing` where `instruction` compares the followed values by identity and branches: a strict (in)equality, or
/// a loose one whose other side holds only objects, `null` or `undefined` (no side converts, so no `valueOf` runs).
fn identity_test(
    instruction: WideInstruction,
    held: &Holders,
    kind: &dyn Fn(Register) -> Option<Val>,
) -> Option<Made> {
    use oxc_ast::ast::BinaryOperator as B;
    if instruction.op().value_step() != Some(ValueStep::CompareJump) {
        return None;
    }
    let operator = instruction.binary_operator_field();
    let strict = operator == B::StrictEquality as u32 || operator == B::StrictInequality as u32;
    let loose = operator == B::Equality as u32 || operator == B::Inequality as u32;
    let sides = unfold::read_registers(instruction).ok()?;
    let objects_only = sides.iter().all(|side| {
        held.follows(*side) || kind(*side).is_some_and(|kind| kind.holds_only_objects())
    });
    (strict || loose && objects_only).then_some(Made::Nothing)
}

/// What `instruction`, which reads a followed register, makes where it keeps the object to the frame (`Made`); `None`
/// where only its callee could (a call), or nothing can. One rule per kind of instruction, the first that answers.
fn kept(instruction: WideInstruction, held: &Holders, walk: Walk) -> Option<Made> {
    copy(instruction, held)
        .or_else(|| truth_test(instruction))
        .or_else(|| field_read(instruction, held))
        .or_else(|| field_store(instruction, held))
        .or_else(|| this_store(instruction, held, walk))
}

/// A copy makes its destination what its source is.
fn copy(instruction: WideInstruction, held: &Holders) -> Option<Made> {
    let source = copied_register(performed(instruction).as_ref())?;
    Some(
        match (held.holders.contains(&source), held.fresh.contains(&source)) {
            (true, _) => Made::Holder,
            (false, true) => Made::Object,
            (false, false) => Made::Nothing,
        },
    )
}

/// A test of one register's truth branches on it and keeps it.
fn truth_test(instruction: WideInstruction) -> Option<Made> {
    let tests = instruction.op().control_flow_layout() == ControlFlowLayout::ConditionalJump
        && unfold::read_registers(instruction).ok()?.len() == 1;
    tests.then_some(Made::Nothing)
}

/// A named read through a followed register keeps it; a field of a holder may be the object.
fn field_read(instruction: WideInstruction, held: &Holders) -> Option<Made> {
    let base = read_base(instruction)?;
    let holder = base
        .register_index()
        .is_some_and(|base| held.holders.contains(&base));
    // A read through `this` names no register: what reads a followed one here reads it as its base.
    Some(if holder { Made::Object } else { Made::Nothing })
}

/// A named store to the object of a value the walk does not follow, or to a holder of that or of the object.
fn field_store(instruction: WideInstruction, held: &Holders) -> Option<Made> {
    if !is_set_field_opcode(instruction) {
        return None;
    }
    let (base, value) = (instruction.register_b(), instruction.register_a());
    let into_holder = held.holders.contains(&base) && held.fresh.contains(&value);
    (held.follows(base) && (!held.follows(value) || into_holder)).then_some(Made::Nothing)
}

/// A store of the object into a field of a `this` that holds it.
fn this_store(instruction: WideInstruction, held: &Holders, walk: Walk) -> Option<Made> {
    let stores = instruction.op().traits().has(Traits::THIS_FIELD_STORE) && walk.this_holds();
    let values = unfold::read_registers(instruction).ok()?;
    (stores
        && values
            .iter()
            .all(|register| !held.holders.contains(register)))
    .then_some(Made::Nothing)
}

impl super::emit::Emitter<'_, '_> {
    /// The object a construction at `pc` of `class` makes, tagged: in the frame where it stays there (`confines`)
    /// and its constructor, run unbound (`own`), does nothing but store fields; its words the tag or the constructor
    /// writes first are left as the cell holds them (`stored_first`).
    pub(super) fn constructed(
        &mut self,
        pc: usize,
        class: u32,
        (constructor, own): (u32, bool),
    ) -> ir::Value {
        let stored = self.stored_words(class, constructor);
        let tagged = self.tagged(class);
        let written = |word| tagged(word) || stored.contains(&word);
        let bytes = self.module.analysis.object_bytes(class);
        let object = if own && self.in_frame(pc, constructor) {
            let object = self.frame_object(bytes);
            self.zero_unwritten(object, bytes.div_ceil(super::heap::FIELD_BYTES), written);
            object
        } else {
            self.allocate(pc, bytes, written)
        };
        self.tag(object, class);
        object
    }

    /// Whether the construction at `pc`, run by `constructor`, keeps its object in the frame: the constructor only
    /// stores fields, the function catches nothing (whose handlers' edges the walk does not take), and no holder lets
    /// the object out (`confines`).
    fn in_frame(&self, pc: usize, constructor: u32) -> bool {
        let bodies = &self.module.analysis.bodies;
        let function = self.module.program.function(bodies.origin(self.index));
        function.handlers.is_empty()
            && super::stored_first::entry(bodies.code(constructor)).only_stores
            && super::param_escape::function_confines(
                (
                    self.module.program,
                    self.module.analysis,
                    &self.module.confined,
                ),
                self.index,
                Walk {
                    origin: Origin::Site(pc),
                    into_this: false,
                },
            )
    }
}
