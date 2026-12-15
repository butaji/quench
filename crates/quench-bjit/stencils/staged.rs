// JS-only interpreter modules share one scope with the scalar machine in staged_root.rs.
/// The words shared with the host, where the staged files name them (`super::shared_words`).
pub(crate) use crate::layout::shared_words;
#[path = "../../quench-runtime/src/staged/stage.rs"]
mod stage;
// The call outcome and its status discriminant table: every call row decides and returns by it.
#[path = "../../quench-runtime/src/staged/helpers/call_outcome.rs"]
pub(crate) mod call_outcome;
#[path = "../../quench-runtime/src/staged/helpers/requicken_trait.rs"]
pub(crate) mod requicken_trait;
#[path = "../../quench-runtime/src/staged/word_ops.rs"]
pub(crate) mod word_ops;
pub(crate) use stage::{
    AllocKind, ArenaStage, CallKind, Family, LoadCell, Passed, Resolve, Stage, StagedRecordSpace,
    StoreCell, Table, run_words_loop, word_bytes, word_offset,
};
#[path = "../../quench-runtime/src/staged/strictness.rs"]
pub(crate) mod strictness;
pub(crate) use strictness::{Sloppy, Strict, Strictness};
#[path = "../../quench-runtime/src/staged/wasm_jump.rs"]
pub(crate) mod wasm_jump;
pub(crate) use wasm_jump::BranchTable;
pub(crate) type Arenas = ();
pub(crate) type Concrete<A = Arenas> = crate::stage::StencilStage<A>;
#[path = "../../quench-runtime/src/staged/region.rs"]
pub(crate) mod region;
#[path = "../../quench-runtime/src/staged/register_frame.rs"]
mod register_frame;
pub(crate) use crate::bytecode::{FieldBase, FieldLookup, Operand, Register};
pub(crate) use crate::typed_ir::Type;
pub(crate) use object::Form;
pub(crate) use register_frame::{
    AllocationFrame, Constant, EnvironmentFrame, Frame, HostStepFrame, Step, jump_if, load_this, logical_not,
    read_arguments_binding, read_initialized_local, read_local, write_initialized_local,
    write_local,
};
#[path = "../../quench-runtime/src/staged/global.rs"]
mod global;
pub(crate) use global::{GlobalBinding, GlobalFrame, lexical_read};
#[path = "../../quench-runtime/src/staged/math.rs"]
pub(crate) mod math;
#[path = "../../quench-runtime/src/staged/numeric.rs"]
pub(crate) mod numeric;
#[path = "../../quench-runtime/src/staged/proof.rs"]
pub(crate) mod proof;
pub(crate) use proof::{
    Float64, Int32, IntOf, Linked, NumberOf, Pinned, Shaped, Tested, Viewed,
};
pub(crate) use quench_edge::{FunctionId, Held};
#[path = "../../quench-runtime/src/staged/builtins.rs"]
pub(crate) mod builtins;
#[path = "../../quench-runtime/src/staged/call_native.rs"]
pub(crate) mod call_native;
pub(crate) use crate::layout::string_layout;
#[path = "../../quench-runtime/src/staged/strings.rs"]
pub(crate) mod strings;
pub(crate) use numeric::{
    ArithFrame, ArithmeticMode, Domain, NegativeZero, NumberOperation, NumberProof, NumericFrame,
    NumericStage, Overflow,
};
#[path = "../../quench-runtime/src/staged/add.rs"]
pub(crate) mod add;
#[path = "../../quench-runtime/src/staged/array_iteration.rs"]
pub(crate) mod array_iteration;
#[path = "../../quench-runtime/src/staged/call.rs"]
pub(crate) mod call;
#[path = "../../quench-runtime/src/staged/code_units.rs"]
pub(crate) mod code_units;
#[path = "../../quench-runtime/src/staged/elements.rs"]
pub(crate) mod elements;
#[path = "../../quench-runtime/src/staged/entry.rs"]
pub(crate) mod entry;
#[path = "../../quench-runtime/src/staged/environment.rs"]
pub(crate) mod environment;
pub(crate) use crate::layout::environment_run_layout;
#[path = "../../quench-runtime/src/staged/counted_loop.rs"]
pub(crate) mod counted_loop;
#[path = "../../quench-runtime/src/staged/guard.rs"]
mod guard;
#[path = "../../quench-runtime/src/staged/ic.rs"]
pub(crate) mod ic;
#[path = "../../quench-runtime/src/staged/ic_flat.rs"]
pub(crate) mod ic_flat;
#[path = "../../quench-runtime/src/staged/ic_read.rs"]
pub(crate) mod ic_read;
#[path = "../../quench-runtime/src/staged/iteration.rs"]
pub(crate) mod iteration;
#[path = "../../quench-runtime/src/staged/naming.rs"]
pub(crate) mod naming;
#[path = "../../quench-runtime/src/staged/narrow.rs"]
mod narrow;
#[path = "../../quench-runtime/src/staged/object.rs"]
pub(crate) mod object;
#[path = "../../quench-runtime/src/staged/parse_int.rs"]
pub(crate) mod parse_int;
#[path = "../../quench-runtime/src/staged/slot_store.rs"]
pub(crate) mod slot_store;
#[path = "../../quench-runtime/src/staged/spans.rs"]
pub(crate) mod spans;
#[path = "../../quench-runtime/src/staged/string_length.rs"]
pub(crate) mod string_length;
#[path = "../../quench-runtime/src/staged/typed_elements.rs"]
pub(crate) mod typed_elements;
#[path = "../../quench-runtime/src/staged/typed_view.rs"]
pub(crate) mod typed_view;
#[path = "../../quench-runtime/src/staged/value.rs"]
pub(crate) mod value;
pub(crate) use value::TruthRule;
#[path = "../../quench-runtime/src/staged/barrier.rs"]
pub(crate) mod barrier;

// The interpreter's whole staged dispatch (call protocol v2 / Futamura: every stencil row is the
// interpreter's staged row run on `StencilStage`). The runtime's `staged.rs` root names the opcode
// catalog, so its leaf modules are included here one by one with the root items they share:
// `Operation` (its decode is the runtime's: `cfg(not(stencil_build))`), the family steps and the
// frame traits. A row builds its `Operation` from its holes and runs the family step over `Places`.
#[path = "../../quench-runtime/src/staged/operation.rs"]
mod operation;
pub(crate) use operation::Operation;
pub(crate) use operation::kind as op_kind;
#[path = "../../quench-runtime/src/staged/steps.rs"]
mod steps;
pub(crate) use steps::{
    step, step_arith_of, step_flow_of, step_generic_of, step_keyed_of, step_local_of,
    step_names_of, step_of, step_property_of, step_value_of,
};
// `names.rs` names its children `routes` and `decoders` by its own directory (`names/`), which only a file
// reached through a module directory resolves: this wrapper mounts the runtime's `staged/` directory and
// glob-imports this root, so `names.rs` sees the staged items it names as `super::*`.
#[path = "../../quench-runtime/src/staged"]
mod staged_dir {
    use super::*;
    pub(crate) mod names;
}
pub(crate) use staged_dir::names;
pub(crate) use names::{GlobalName, LocalStep, Protocol};
#[path = "../../quench-runtime/src/staged/callout.rs"]
mod callout;
#[path = "../../quench-runtime/src/staged/captures.rs"]
mod captures;
#[path = "../../quench-runtime/src/staged/control.rs"]
mod control;
#[path = "../../quench-runtime/src/staged/generic.rs"]
mod generic;
pub(crate) use callout::{GeneralBinary, KeyedStore, NamedStore, NumericUpdate};
#[path = "../../quench-runtime/src/staged/spread.rs"]
mod spread;
pub(crate) use spread::{GatheredCall, Passing};
#[path = "../../quench-runtime/src/staged/compare.rs"]
pub(crate) mod compare;
pub(crate) use compare::Comparison;
#[path = "../../quench-runtime/src/staged/delete.rs"]
mod delete;
#[path = "../../quench-runtime/src/staged/element_frame.rs"]
mod element_frame;
#[path = "../../quench-runtime/src/staged/element_rows.rs"]
pub(crate) mod element_rows;
#[path = "../../quench-runtime/src/staged/stencil_rows.rs"]
pub(crate) mod stencil_rows;
#[path = "../../quench-runtime/src/staged/heap.rs"]
mod heap;
#[path = "../../quench-runtime/src/staged/bump.rs"]
pub(crate) mod bump;
pub(crate) use element_frame::ElementFrame;
#[path = "../../quench-runtime/src/staged/property.rs"]
pub(crate) mod property;
pub(crate) use property::{NoPlans, PropertyFrame};
#[path = "../../quench-runtime/src/staged/plan_fields.rs"]
pub(crate) mod plan_fields;
#[path = "../../quench-runtime/src/staged/property_write.rs"]
mod property_write;
#[path = "../../quench-runtime/src/staged/store.rs"]
pub(crate) mod store;
// Sealed records are a closed program's layout: the property rows name their plan, which no stencil holds.
#[path = "../../quench-runtime/src/staged/forms.rs"]
pub(crate) mod forms;
#[path = "../../quench-runtime/src/staged/holder.rs"]
pub(crate) mod holder;
#[allow(dead_code)]
#[path = "../../quench-runtime/src/staged/sealed.rs"]
pub(crate) mod sealed;
pub(crate) use forms::{Arguments, CallFacts, Callee, Invocation, Receiver, RegisterList};
// The runtime's root names its stencil layout numbers `layout_offsets`; the stencils' are `crate::layout`.
pub(crate) use crate::layout as layout_offsets;
#[path = "../../quench-runtime/src/staged/native_frame.rs"]
pub(crate) mod native_frame;
#[path = "../../quench-runtime/src/staged/protocol.rs"]
pub(crate) mod protocol;
pub(crate) use protocol::CallOperation;
#[path = "../../quench-runtime/src/staged/call_leaf.rs"]
pub(crate) mod call_leaf;
#[path = "../../quench-runtime/src/staged/call_body.rs"]
pub(crate) mod call_body;
#[path = "../../quench-runtime/src/staged/body_entry.rs"]
pub(crate) mod body_entry;
#[path = "../../quench-runtime/src/staged/invoke.rs"]
pub(crate) mod invoke;
pub(crate) use invoke::{CallFrame, Entered, Room};
#[path = "../../quench-runtime/src/staged/plan.rs"]
pub(crate) mod plan;
pub(crate) use plan::{CallEntry, CalleeKind, DirectPlan, Identity};
#[path = "../../quench-runtime/src/staged/allocation.rs"]
mod allocation;
#[path = "../../quench-runtime/src/staged/native_call.rs"]
mod native_call;
pub(crate) use allocation::Allocation;
#[path = "../../quench-runtime/src/staged/flow.rs"]
pub(crate) mod flow;
#[path = "../../quench-runtime/src/staged/poll.rs"]
pub(crate) mod poll;
#[path = "../../quench-runtime/src/staged/edge.rs"]
mod edge;
pub(crate) use edge::Edge;
pub(crate) use quench_facts::fact_edge::{EdgeEvent, FactEdge};
