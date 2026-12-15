//! The staged step of a closed instruction (`step`): which row families its plans admit, its decoded operation, and what
//! its outcome defines in the caller's homes.
use super::calls::{Called, Emitters};
use super::frame::ClosedFrame;
use super::*;
use quench_runtime::bytecode::{ControlFlowLayout, Decoder};
use quench_runtime::staged::closed_world::Facts;
use quench_runtime::staged::proofs::RowFacts;
use quench_runtime::staged::guided::{Guided, GuidedFrame, GuidedWord};

/// What a register or flow step did: defined its registers, realized its own jump or branch on its plan's successor
/// blocks, ended in control the caller realizes (a return, raise or branch table), or decoded a call site the caller
/// realizes (its callee is a closed function or host edge of its facts).
#[derive(Debug, Clone, Copy)]
pub enum Stepped {
    Value,
    Realized,
    Control(Flow),
    Call(staged::Invocation),
}

/// `instruction` emitted into `builder` by its staged row (`staged::step`, decoded by `Operation::decode`
/// over `context`) over the caller's `homes` and the instruction's property `plans`, where its row family
/// is one this frame answers whole (`Decoder::Flow`: moves, constants, jumps, returns; `Decoder::Property`
/// with a plan: sealed fields): `Ok(None)` for any other instruction (no code emitted), `Err(Residue)` where
/// the row read a register no word holds, reached the miss, or left the step unresolved. A field read
/// defines the instruction's result register with the word its plan names.
pub fn step(
    builder: &mut Builder<'_>,
    homes: &mut impl Homes,
    (plans, facts): (ClosedPlans, &Facts),
    instruction: WideInstruction,
    context: DecodeContext<'_>,
    emitters: Emitters<'_>,
) -> Result<Option<Stepped>, Residue> {
    let mut plans = plans;
    complete_plans(&mut plans, builder, homes, instruction)?;
    let Some(operation) = decoded_operation(&plans, instruction, context, homes.row()) else {
        return Ok(None);
    };
    // A projected no-op has no residual access requiring a plan, and a Static result needs none to define nothing.
    if !matches!(operation, staged::Operation::Nop) && !plans.static_result && !admitted(&plans, instruction.op().staged()) {
        return Ok(None);
    }
    // A caller's trap block may be reached: no instruction since counts as a residue (`has_predecessor`).
    let miss = plans
        .trap
        .map_or_else(|| miss_block(builder), |trap| (trap, usize::MAX));
    let (step, called) = run_row(builder, &mut *homes, (&plans, facts), miss, context, operation, emitters)?;
    settle(builder, homes, &plans, instruction, step, called)
}

/// Complete local initialization and known-value reads from the frame's facts.
fn complete_plans(
    plans: &mut ClosedPlans,
    builder: &mut Builder<'_>,
    homes: &mut impl Homes,
    instruction: WideInstruction,
) -> Result<(), Residue> {
    use staged::abstract_frame::Effect;
    let effect = homes.row().and_then(RowFacts::effect);
    views::prepare(builder, homes, plans, effect)?;
    if let Some(Effect::Constant(value)) = effect
        && matches!(instruction.op().staged(), Some(Decoder::Property | Decoder::Element))
    {
        plans.host = Some(immediate(builder, value).ok_or(Residue)?);
    }
    let literal = homes.row().and_then(RowFacts::literal);
    if let Some(index) = literal {
        let address = homes.string_address(builder, index).ok_or(Residue)?;
        plans.host = Some((address, Rep::Word));
    }
    if plans.environment && plans.initialized.is_none() && instruction.op().staged() == Some(Decoder::Local) {
        plans.initialized = homes.locals().and_then(|locals| locals.initialized(instruction));
    }
    if let Some((word, rep)) = plans.host {
        match instruction.op().staged() {
            Some(Decoder::Property) => plans.field = Some(FieldAt::Known(Some((word, rep)))),
            Some(Decoder::Element) => plans.element_read = Some(ElementAt::Known(word, rep)),
            _ => {}
        }
    }
    Ok(())
}

/// The staged row of `operation` emitted into `builder` over the caller's `homes`: its step and the call
/// site it decoded, or `Err(Residue)` where the row read no word or reached the `miss` (`miss_block`).
fn run_row(
    builder: &mut Builder<'_>,
    homes: &mut impl Homes,
    (plans, facts): (&ClosedPlans, &Facts),
    miss: (ir::Block, usize),
    context: DecodeContext<'_>,
    operation: staged::Operation<GuidedWord<Emit<'_, '_>>, EmitProof>,
    emitters: Emitters<'_>,
) -> Result<(staged::Step<ir::Value, Flow>, Option<Called>), Residue> {
    let (step, called, residue) = execute(builder, homes, (plans, facts), miss.0, context, operation, emitters);
    // A Static result reads its operands as the caller's values: a read with no word is no residue there.
    if (residue && !plans.static_result) || has_predecessor(builder, miss) {
        return Err(Residue);
    }
    Ok((step, called))
}

/// The row's step over `homes`, with the call site it decoded and whether it read a register no word holds
/// or reached the `miss` block (the residue, which `run_row` turns into `Err`).
fn execute(
    builder: &mut Builder<'_>,
    homes: &mut impl Homes,
    (plans, facts): (&ClosedPlans, &Facts),
    miss: ir::Block,
    context: DecodeContext<'_>,
    operation: staged::Operation<GuidedWord<Emit<'_, '_>>, EmitProof>,
    emitters: Emitters<'_>,
) -> (
    staged::Step<ir::Value, Flow>,
    Option<Called>,
    bool,
) {
    let mut stage = Emit {
        builder: &mut *builder,
        property_values: None,
        gate: None,
        payload: None,
    };
    let mut frame = ClosedFrame { homes, miss, residue: false, plans, called: None, context, emitters };
    // A `super(...)` is the call of the frame's `this` the caller realizes (`Stepped::Call`), not a word here; its edge
    // test is emitted in the row, as a call's is (`guarded_call`).
    if let Some(site) = operation.super_invocation() {
        return (staged::Step::Unresolved, frame.guarded_call(&mut stage, &site), false);
    }
    let registers = frame.homes.register_count();
    let mut guided = GuidedFrame::new(&mut frame, registers, |frame, register| {
        frame.homes.slot(register)
    });
    let step = Guided::run(&mut stage, facts, |stage| {
        staged::step(stage, &mut guided, operation)
    });
    (word_step(step), frame.called, frame.residue)
}

/// The step of a row whose value is its word: the word without the tag it carries beside it.
fn word_step<W, T, C>(step: staged::Step<(W, T), C>) -> staged::Step<W, C> {
    match step {
        staged::Step::Value((word, _)) => staged::Step::Value(word),
        staged::Step::Control(flow) => staged::Step::Control(flow),
        staged::Step::Unresolved => staged::Step::Unresolved,
    }
}

/// Whether the plans admit an instruction of row family `decoder` (`None`: no staged row, so none).
fn admitted(plans: &ClosedPlans, decoder: Option<Decoder>) -> bool {
    match decoder {
        Some(Decoder::Flow) => true,
        Some(Decoder::Value) => value_admitted(plans),
        Some(Decoder::Names | Decoder::Local) => environment_admitted(plans),
        Some(Decoder::Literal) => plans.allocated.is_some() || plans.element_write.is_some(),
        Some(Decoder::Element) => element_admitted(plans),
        Some(other) => access_admitted(plans, other),
        None => false,
    }
}

fn element_admitted(plans: &ClosedPlans) -> bool {
    plans.local_element.is_some() || plans.element_read.is_some()
        || plans.element_store.is_some() || plans.named.is_some()
}

/// Whether the plans admit the value rows: a number, `this`, an environment slot, an edge's value or a generic comparison.
fn value_admitted(plans: &ClosedPlans) -> bool {
    plans.this
        || plans.slot.is_some()
        || plans.host.is_some()
        || plans.text.is_some()
        || plans.generic
}

/// Whether the plans admit the environment and frame-local rows: the caller's frame slots, a store, a slot or a cleanup.
fn environment_admitted(plans: &ClosedPlans) -> bool {
    plans.environment || plans.store.is_some() || plans.slot.is_some() || plans.cleanup
}

/// Whether the plans admit the access rows: properties, calls, generic operators, proved names and branch tables.
fn access_admitted(plans: &ClosedPlans, decoder: Decoder) -> bool {
    match decoder {
        Decoder::Property => plans.field.is_some() || plans.store.is_some(),
        Decoder::Call => plans.call,
        Decoder::Generic => plans.generic,
        Decoder::Proved => plans.unbound.is_some(),
        Decoder::WasmJump => plans.table,
        _ => false,
    }
}

/// The operation an admitted instruction decodes to under the plans' facts: a literal and a name read decode under
/// their proofs (`EmitProof`), any other under the decode context.
fn decoded_operation<W>(
    plans: &ClosedPlans,
    instruction: WideInstruction,
    context: DecodeContext<'_>,
    facts: Option<&RowFacts>,
) -> Option<staged::Operation<W, EmitProof>> {
    let decoded = staged::Operation::<W, EmitProof>::decode_projected(
        instruction,
        context,
        (|| EmitProof::Allocation, EmitProof::GlobalRead),
        plans.unobserved_return_count,
    );
    decoded.map(|operation| {
        operation
            .projected(facts)
            .initialized(plans.initialized)
            .defined(plans)
            .decided(plans.truth)
            .resumed(plans.resumes)
    })
}

/// The outcome of an admitted step: its word defines the instruction's result register in the representation its plan
/// names, a control transfer is the caller's to realize, and a step left unresolved is residue.
fn settle(
    builder: &mut Builder<'_>,
    homes: &mut impl Homes,
    plans: &ClosedPlans,
    instruction: WideInstruction,
    step: staged::Step<ir::Value, Flow>,
    called: Option<Called>,
) -> Result<Option<Stepped>, Residue> {
    match called {
        Some(Called::Invoke(site)) => return Ok(Some(Stepped::Call(site))),
        Some(Called::Done { falls: true }) => return Ok(Some(Stepped::Value)),
        Some(Called::Done { falls: false } | Called::Raised) => return Ok(Some(Stepped::Realized)),
        None => {}
    }
    match step {
        staged::Step::Value(word) => {
            // A Static result defines no word: the caller holds its value whole.
            if let Some((word, rep)) = plans.defined(word).filter(|_| !plans.static_result) {
                let word = byte_of(builder, word, rep);
                homes.write(builder, instruction.result_register(), word, rep)
            }
            Ok(Some(Stepped::Value))
        }
        staged::Step::Control(flow) => control(builder, plans.successors, instruction.op().control_flow_layout(), flow),
        _ => Err(Residue),
    }
}

/// A flow row's control: a jump or branch is realized on the successor blocks (`successors`, a conditional jump's
/// fall-through first, then its taken target), where a successor with no block is residue; a return, raise or
/// branch table is the caller's to realize.
fn control(
    builder: &mut Builder<'_>,
    successors: [Option<ir::Block>; 2],
    layout: ControlFlowLayout,
    flow: Flow,
) -> Result<Option<Stepped>, Residue> {
    match flow {
        Flow::Jump => {
            // Folding a conditional changes the operation, but the plan
            // still lists the original fall-through before the taken edge.
            let taken = match layout {
                ControlFlowLayout::ConditionalJump => successors[1],
                ControlFlowLayout::Jump => successors[0],
                _ => return Err(Residue),
            };
            closed_code::jump(builder, taken.ok_or(Residue)?, &[]);
            Ok(Some(Stepped::Realized))
        }
        Flow::Branch(condition) => {
            let (on, taken) = (successors[0].ok_or(Residue)?, successors[1].ok_or(Residue)?);
            branch(builder, condition, taken, on);
            Ok(Some(Stepped::Realized))
        }
        flow => Ok(Some(Stepped::Control(flow))),
    }
}
