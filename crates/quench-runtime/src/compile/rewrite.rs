use super::liveness::{RegisterSet, register_bit};
use super::*;
use crate::bytecode::{
    ControlFlowLayout, FieldLayout, ImmediateRole, InstructionField, OPCODE_COUNT,
    Superinstruction, Traits, WideInstruction, negated_jump, op_table, row_ops, strict_variant,
    the_op, widen,
};
mod copies;
use copies::forward_move_sources;
use dead_moves::*;
mod transfers;
use transfers::fresh_transfers;
mod coalesce;
mod dead_moves;
mod loop_constants;
mod once;
pub(super) use crate::bytecode::OpSet;
use coalesce::{coalesce_distant_producer_moves, parameter_storage};
pub(super) use loop_constants::hoist_loop_constants;
use once::{rewrite_once, rewrite_super_window};

/// The one op each role names, derived from the catalog. The rewriter spells its ops by role,
/// never by name: `NOP` is the filler of removed instructions, `MOVE` the register copy.
pub(super) const NOP: Op = the_op(Traits::NO_OP);
const MOVE: Op = the_op(Traits::REGISTER_COPY);
const RETURN: Op = the_op(Traits::RETURN_VALUE);
pub(super) const JUMP: Op = the_op(Traits::UNCONDITIONAL_JUMP);
const JUMP_BINARY_FALSE: Op = the_op(Traits::FUSED_BINARY_JUMP);
const SUPER_CONST_ARRAY_OBJECT2: Op = the_op(Traits::FUSED_CONST_ARRAY_OBJECT2);
/// The `[MakeConstArray, Binary, Binary, MakeObject2]` window `SUPER_CONST_ARRAY_OBJECT2` fuses,
/// in order, each element named by its trait.
pub(super) const CONST_ARRAY_OBJECT2: [Op; 4] = [
    the_op(Traits::CONST_ARRAY_OBJECT2_HEAD),
    the_op(Traits::CONST_ARRAY_OBJECT2_OPERAND),
    the_op(Traits::CONST_ARRAY_OBJECT2_OPERAND),
    the_op(Traits::CONST_ARRAY_OBJECT2_TAIL),
];
/// Each jump's opposite-polarity twin (`JumpTrue` and `JumpFalse`), and each sloppy property store's
/// strict form, both derived from the rows' traits and encodings.
const NEGATED_JUMPS: [Option<Op>; OPCODE_COUNT] = op_table!(None, op => negated_jump(op));
const STRICT_VARIANTS: [Option<Op>; OPCODE_COUNT] = op_table!(None, op => strict_variant(op));

macro_rules! fusion_recipes {
    ($($recipe:ident => $handler:expr;)+) => {
        #[derive(Clone, Copy)]
        enum Recipe { $($recipe),+ }

        fn apply_recipe(
            recipe: Recipe,
            first: Instr,
            second: Instr,
            fields: &mut SiteTable<'_, FieldSite>,
        ) -> Option<Instr> {
            match recipe {
                $(Recipe::$recipe => ($handler)(first, second, fields)),+
            }
        }
    };
}

// Ordered recipe entries are the complete overlap and semantic policy. The
// macro derives recipe identity, pattern rows, and recipe dispatch together.
// An empty pattern list means the recipe's pairs are derived from the opcode rows
// (`rules_for`), never listed by hand.
fusion_recipes! {
    // Derived: a `CONSTANT_PRODUCERS` op, then an op whose B and C are `Operand` slots
    // (`CONSTANT_LEFT_SITES`). Left is tried before right, as the listed pairs were.
    ConstantLeft =>
        |first: Instr, mut second: Instr, _: &mut SiteTable<'_, FieldSite>| {
            let result = first.result_register();
            let constant = Operand::constant(first.constant_index() as u32)?;
            if second.operand_b().register_index() != Some(result) { return None; }
            second.set_operand_b(constant)?;
            if second.operand_c().register_index() == Some(result) {
                second.set_operand_c(constant)?;
            }
            Some(second)
        };
    // Derived: a `CONSTANT_PRODUCERS` op, then any op whose C is an `Operand` (`CONSTANT_RIGHT_SITES`).
    ConstantRight =>
        |first: Instr, mut second: Instr, _: &mut SiteTable<'_, FieldSite>| {
            if second.operand_c().register_index() != Some(first.result_register()) { return None; }
            second.set_operand_c(Operand::constant(first.constant_index() as u32)?)?;
            Some(second)
        };
    // Derived: a `FRAME_LOCAL_STORE` op, then a `FRAME_LOCAL_LOAD` op of the same slot. The slot
    // check stays here, a per-instruction condition.
    StoreLoadLocal =>
        |mut first: Instr, second: Instr, _: &mut SiteTable<'_, FieldSite>| {
            if first.optional_register_b().is_some() || first.local_slot() != second.local_slot() { return None; }
            first.set_optional_register_b(Some(second.result_register()));
            Some(first)
        };
    // Derived: a `LOCAL_READERS` op, then a `FIELD_LOOKUPS` op reading its result as the base.
    LocalField =>
        |first: Instr, mut second: Instr, _: &mut SiteTable<'_, FieldSite>| {
            if first.numeric_local_store_target().is_some() || second.writes_current_this() {
                return None;
            }
            let crate::bytecode::FieldLookup::Atom { base, .. } = second.field_lookup()? else {
                return None;
            };
            if base.register_index() != Some(first.result_register()) {
                return None;
            }
            let local = u16::try_from(first.local_slot()).ok()?;
            // A local past the packed field domain keeps the pair.
            second.try_set_b(crate::bytecode::FieldBase::local(local)?.0)?;
            Some(second)
        };
    // Derived like `ReturnResult`: every op whose row writes one plain result (`plain_producer`).
    ProducerMove => |mut first: Instr, second: Instr, _: &mut SiteTable<'_, FieldSite>| {
        if second.register_b() != first.result_register() { return None; }
        first.set_result_register(second.result_register());
        Some(first)
    };
    // Derived: a `BINARY_RESULT` op, then a `JUMPS_ON_FALSE` op. The comparison-only condition is a
    // property of the operator (`fuses_with_jump_operator`), a per-instruction check kept here.
    BinaryJumpFalse =>
        |first: Instr, second: Instr, _: &mut SiteTable<'_, FieldSite>| {
            if first.result_register() != second.register_a() { return None; }
            // Only a comparison fuses (`ast::fuses_with_jump`): an arithmetic or bitwise
            // result stays a Number row whose truthiness the jump tests.
            if !super::ast::fuses_with_jump_operator(first.binary_operator()) { return None; }
            Some(Instr::new(
                JUMP_BINARY_FALSE,
                first.binary_operator() as u16,
                first.operand_b().0,
                first.operand_c().0,
                second.jump_target(),
            ))
        };
    // Its pairs are derived, not listed: every op whose row declares a returnable result
    // (`ResultLayout::allows_return`) followed by the `Return` of that result (`rules_for`).
    ReturnResult => |mut first: Instr, second: Instr, _: &mut SiteTable<'_, FieldSite>| {
        if first.result_register() != second.register_a() { return None; }
        first.set_returns_from_frame();
        Some(first)
    };
    // Derived: a `ReturnableAndThis` op (`allows_this_write`, which is `GetField` alone), then a
    // `THIS_FIELD_SINK` op. `SetThisFieldStrict` is untagged, so a strict store stays a separate op.
    GetSetThis =>
        |mut first: Instr, second: Instr, fields: &mut SiteTable<'_, FieldSite>| {
            if first.result_register() != second.register_a() { return None; }
            let sink = (second.atom_index(), second.cache_site_index());
            match first.field_lookup()? {
                // A nested read sinks only where the lane's sinking row answers it; measured on richards, most
                // sinks took the general read and store (`row_get_field_sink`), so the pair stays two rows.
                crate::bytecode::FieldLookup::Site(_) if !SINK_NESTED_READS => return None,
                crate::bytecode::FieldLookup::Site(index) => {
                    let site = fields.get_mut(index)?;
                    if site.sink.is_some() { return None; }
                    site.sink = Some(sink);
                }
                // A one-hop read keeps its own row and the store its own: the lane's sinking row plans
                // only a nested read's two hops (`NESTED_SITE`), so a one-hop sink took the general
                // read and store every time.
                crate::bytecode::FieldLookup::Atom { .. } => return None,
            }
            first.set_this_result();
            Some(first)
        };
}

/// Whether `GetSetThis` fuses a nested read (`FieldLookup::Site`) with its store.
const SINK_NESTED_READS: bool = false;

pub(super) fn apply(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &mut SiteTable<'_, Superinstruction>,
    scratch: &mut CompileScratch,
) {
    let input = function.code.len();
    thread_jumps(function);
    invert_branches_over_jumps(function);
    let mut changed_passes = 0;
    while rewrite_super_window(function, superinstructions) {
        changed_passes += 1;
    }
    // Each pass hands the liveness of the code it leaves unchanged to the next.
    let mut liveness = None;
    changed_passes += run_later_passes(
        function,
        methods,
        field_sites,
        superinstructions,
        &mut liveness,
        scratch,
    );
    if let Some(facts) = liveness {
        facts.recycle(scratch);
    }
    trace_rewrite(input, function, changed_passes);
}

/// The three passes after the window rewrite, each handing its liveness to the next; returns how
/// many of them changed the code.
fn run_later_passes(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &mut SiteTable<'_, Superinstruction>,
    liveness: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> usize {
    let mut changed = 0;
    changed += usize::from(coalesce_distant_producer_moves(
        function,
        methods,
        field_sites.as_slice(),
        superinstructions.as_slice(),
        liveness,
        scratch,
    ));
    changed += usize::from(forward_move_sources(
        function,
        methods,
        field_sites.as_slice(),
        superinstructions.as_slice(),
        liveness,
        scratch,
    ));
    changed += usize::from(rewrite_once(
        function,
        methods,
        field_sites,
        superinstructions.as_slice(),
        liveness,
        scratch,
    ));
    changed
}

/// The rewrite's trace record of `input` instructions in and `function` out, when that channel is on.
fn trace_rewrite(input: usize, function: &BcFunction, changed_passes: usize) {
    if crate::trace::Channel::Rewrite.on() {
        eprintln!(
            "{{\"kind\":\"quench-rewrite\",\"input\":{input},\"output\":{},\"changed_passes\":{changed_passes},\"scans\":{}}}",
            function.code.len(),
            changed_passes + 1
        );
    }
}

mod removal;
pub(super) use removal::*;
mod code_liveness;
use code_liveness::*;
mod returns;
pub(super) use returns::*;
mod producers;
pub(super) use producers::*;
mod rules;
use rules::*;
mod liveness_queries;
pub(super) use liveness_queries::*;
mod relocation;
pub(super) use relocation::*;
