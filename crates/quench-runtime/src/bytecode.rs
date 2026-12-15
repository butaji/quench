use smallvec::SmallVec;

/// An enum's residual-binary tags, one list for both directions: `binary_tag` writes a variant's
/// tag and `from_binary_tag` reads it back, so the two cannot disagree (a tag given twice is an
/// unreachable pattern, which the build rejects).
macro_rules! binary_tags {
    ($ty:ident { $($variant:ident = $tag:literal),* $(,)? }) => {
        impl $ty {
            /// This variant's tag in the residual binary (`from_binary_tag` reads it back).
            pub(crate) const fn binary_tag(self) -> u8 {
                match self { $(Self::$variant => $tag),* }
            }

            /// The variant tagged `tag` (`binary_tag`), if any.
            pub(crate) const fn from_binary_tag(tag: u8) -> Option<Self> {
                match tag { $($tag => Some(Self::$variant),)* _ => None }
            }
        }
    };
}

pub(crate) mod declared_types;
mod internal_bindings;
mod module_records;
pub(crate) use declared_types::{
    Declared, DeclaredKind, DeclaredLocal, DeclaredLocalMember, DeclaredMember, DeclaredParameter,
    DeclaredParameterClass, DeclaredSignature, DeclaredTypes, EnumConstant, SavedTypeName,
    TOP_LEVEL,
};
pub use internal_bindings::*;
pub use module_records::{
    ModuleImportBinding, ModuleImportName, ModuleRequest, ModuleRequestPhase,
};
pub(crate) use module_records::{
    ModuleImportNameKind, ModuleLinkPlan, ModuleReexport, ModuleReexportKind,
};
pub const LEXICAL_THIS_BINDING: &str = "\0quench:lexical-this";
pub const NEW_TARGET_BINDING: &str = "\0quench:new-target";

mod ids;
pub use ids::{Atom, Register};

mod slot_records;
pub(crate) use slot_records::{DeferredRecord, ReceiverPath};
pub(crate) mod append_vec;
mod atoms;
mod control_flow;
mod fold;
pub use fold::{Analysis, Backward, Cfg, Direction, Forward, fold_cfg};
pub(crate) mod initialization;
pub use initialization::{Initialized, InitializedSlot};
mod initializer_stores;
mod source_text_snapshot;
mod super_initializer;
#[allow(unused_imports)]
pub use initializer_stores::{
    InitializerConstant, InitializerStore, InitializerValue, NESTED_ARGUMENTS, NESTED_CHAIN,
    NestedConstruct,
};
mod environment_clone;
pub(crate) use environment_clone::Resets;
pub use environment_clone::{EnvironmentClone, EnvironmentClones};
mod field_store;
#[allow(unused_imports)]
pub use field_store::{FieldStore, StoreReceiver};
mod call_plan;
pub use call_plan::{CALL_PLAN_FLAG_COUNT, CallPlan};
mod binding_time;
mod instruction;
mod name_bindings;
mod register_list;
pub(crate) use name_bindings::{CapturedNames, NameBindings};
mod numeric_ops;
mod op_classes;
mod op_scan;
mod remap_atoms;
mod rest_alias;
mod typeof_names;
mod unary_operators;
pub use unary_operators::*;
mod source_positions;
pub(crate) use source_positions::{SourcePositions, SourcePositionsBuilder};
mod function_caches;
pub(crate) use atoms::AtomText;
pub use atoms::{AtomSequence, AtomTable};
pub use function_caches::{FunctionCaches, LazyFlag, PROVEN_ARGS_SEEDS, ProvenArgsEntry};

/// Infix of the compiler's hidden atom for a named function expression's own binding:
/// `{name}{SELF_BINDING_MARKER}{function id}`.
pub(crate) const SELF_BINDING_MARKER: &str = "\0quench:self-binding:";
/// Prefix of the compiler's hidden local for a block-scoped binding renamed apart from a
/// same-named binding of its function: `{BLOCK_BINDING_MARKER}{name}`.
pub(crate) const BLOCK_BINDING_MARKER: &str = "\0quench:block-binding:";
/// Prefix of a compiler temporary only its own function's code addresses through its slot (a loop's
/// iterator, a `finally` block's pending completion, a destructured catch value): no runtime lookup
/// names it, so it needs no environment slot beside the closures its function makes.
pub(crate) const FRAME_TEMPORARY_PREFIX: &str = "\0quench:frame:";
/// Separates the count `hidden_local` appends to a repeated hidden name; no source name has it.
pub(crate) const HIDDEN_LOCAL_SUFFIX: char = '\0';
/// The name a hidden renamed block binding has in source; other names are unchanged.
pub(crate) fn source_binding_name(name: &str) -> &str {
    name.strip_prefix(BLOCK_BINDING_MARKER)
        .map_or(name, |name| {
            name.split(HIDDEN_LOCAL_SUFFIX).next().unwrap_or(name)
        })
}
/// Whether a local named `name` must live in its function's environment whatever its
/// captures: other hidden bindings (lexical `this`, `new.target`, home objects, private
/// names, ...) are reached by name, not only through capture slots. A renamed block binding
/// a hidden argument slot (`HIDDEN_PARAMETER_PREFIX`) and a frame temporary (`FRAME_TEMPORARY_PREFIX`)
/// are reached only through their slots.
pub(crate) fn local_name_requires_environment(name: &str) -> bool {
    name.starts_with('\0')
        && !name.starts_with(BLOCK_BINDING_MARKER)
        && !name.starts_with(HIDDEN_PARAMETER_PREFIX)
        && !name.starts_with(FRAME_TEMPORARY_PREFIX)
}
/// The prefix of a class's home-object binding, which private brand checks and `super`
/// resolve by name through the enclosing environments.
pub(crate) const HOME_BINDING_PREFIX: &str = "\0quench:home:";
/// Whether the runtime finds local `name` by name from outside its own activation, so a
/// closure that never captures it may still read it: a home object (`HOME_BINDING_PREFIX`),
/// or a compiler binding its function's environment declares (`declares_environment_atom`),
/// which by-name loads of compiler bindings resolve (asked lazily: it scans the atoms).
pub(crate) fn local_name_read_by_name(
    name: &str,
    declared_in_environment: impl FnOnce() -> bool,
) -> bool {
    name.starts_with(HOME_BINDING_PREFIX)
        || (local_name_requires_environment(name) && declared_in_environment())
}
#[allow(unused_imports)]
pub use control_flow::{
    Algebra, ControlEdge, Dataflow, Successors, branch_table_entries, entered_only_by_fallthrough,
    falls_into_next, fold, fold_code, for_each_instruction_successor, instruction_successors,
    jump_edge, may_repeat, reachable_from, solve,
};
pub use instruction::Instr;
pub use instruction::WideInstruction;
pub use instruction::WrittenRegisters;
pub(crate) use numeric_ops::specialized_numeric_op;
pub use register_list::{ARRAY_LITERAL_WINDOW, RegisterList};
pub const RETURN_REGISTER: u16 = 1 << 15;
/// Property cache sites are 16-bit. A program with more sites than that gives every site
/// past the range this last one, for which the VM never records a cache entry, so those
/// sites always take the uncached lookup.
#[quench_macros::test_visible]
pub(crate) const SHARED_UNCACHED_SITE: u16 = u16::MAX - 1;
/// The sites below `SHARED_UNCACHED_SITE` a program shares by property name once its
/// `UNIQUE_CACHE_SITES` run out: every named load, or every named store, of one atom past
/// that point names the same one (`Compiler::name_shared_cache_site`). A site's entries are
/// right for its single atom whichever instruction records them; the loads and stores of a
/// name keep separate sites, since a load's entry (a read-only field, an inherited holder)
/// is no store's. TypeScript's 3.6 MB bundle runs out of unique sites before its node and
/// symbol constructors, whose `this` field adds went uncached.
pub(crate) const NAME_SHARED_CACHE_SITES: u16 = 8192;
/// The sites a program numbers one per instruction, below the name-shared ones.
#[quench_macros::test_visible]
pub(crate) const UNIQUE_CACHE_SITES: u16 = SHARED_UNCACHED_SITE - NAME_SHARED_CACHE_SITES;
/// The realm index a global lexical declaration's slot holds while the active realm binds no
/// binding of its name there (`GlobalDeclarations::slots`).
pub(crate) const NO_REALM_BINDING: u16 = u16::MAX;
pub(crate) const INLINE_OBJECT_SITE_ATOMS: usize = 2;
pub use crate::units::MAX_ARRAY_LENGTH;

mod denotation;
mod op_catalog;
mod op_routes;
mod op_roles;
mod opcode_table;
pub use op_catalog::{
    Class, Decoder, GenericStep, JsDenotation, OPCODE_COUNT, OwnedStep, Traits, ValueStep,
    opcode_name,
};
pub(crate) use op_catalog::{AllocationRoute, MethodReceiver, SpreadRoute};
pub(crate) use op_routes::{
    ProtocolClassRoute, ProtocolLiteralRoute, ProtocolOwnedRoute, ProtocolValueRoute, ProtocolWasmRoute,
    WasmAtomicRoute, WasmCompareRoute, WasmExceptionRoute, WasmFloatRoute, WasmJumpRoute, WasmMemoryRoute, WasmOperandRoute,
};
pub(crate) use op_roles::{
    CALL_INVOKE, JUMP_IF_FALSE, OpSet, REGISTER_MOVE, RETURN_OP,
    SLOPPY_ELEMENT_STORE, env_local_twin, negated_jump, op_table, row_ops, strict_variant, the_op,
};

macro_rules! opcodes {
    ($d:tt; $($name:ident; layout $layout:ident $(; meaning $immediate_role:ident)? $(; flow $flow:ident)? $(; js $js_denotation:ident)? ; class $class:ident ; staged $decoder:ident ; spread_route $spread:ident ; method_receiver $receiver:ident ; allocation_route $allocation:ident; protocol_class_route $pc:ident; protocol_literal_route $pl:ident; protocol_owned_route $po:ident; protocol_value_route $pv:ident; protocol_wasm_route $pw:ident; wasm_atomic_route $wa:ident; wasm_exception_route $we:ident; wasm_jump_route $wj:ident; wasm_float_route $wf:ident; wasm_memory_route $wm:ident; wasm_operand_route $wo:ident; wasm_compare_route $wc:ident $(; step $step:ident)? $(; owned $owned:ident)? $(; value $value:ident)? $(; traits $($trait:ident)+)?, @ $result:ident, @ fields($a:ident, $b:ident, $c:ident)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u16)]
        #[quench_macros::native_operation_exports(20, "quench_js_op_")]
        pub enum Op { $($name),+ }

        quench_macros::opcode_emitters! { $($name ($a, $b, $c) [$($immediate_role)?]),+ }

        impl Op {
            pub const COUNT: usize = [$(stringify!($name)),+].len();
            pub const NAMES: [&'static str; Self::COUNT] = [$(stringify!($name)),+];
            crate::bytecode::op_routes::route_tables! { $($name $pc $pl $po $pv $pw $wa $we $wj $wc $wf $wm $wo;)+ }
            const CLASSES: [Class; Self::COUNT] = [$(opcodes!(@class $class)),+];
            #[inline(always)] pub const fn class(self) -> Class { Self::CLASSES[self as usize] }
            const TRAITS: [Traits; Self::COUNT] = [$(opcodes!(@traits $($($trait)+)?)),+];
            #[inline(always)] pub const fn traits(self) -> Traits { Self::TRAITS[self as usize] }
            const DECODERS: [Option<Decoder>; Self::COUNT] = [$(opcodes!(@staged $decoder)),+];
            #[inline(always)] pub const fn staged(self) -> Option<Decoder> { Self::DECODERS[self as usize] }
            /// The spread or super call row the staged spread decoder reads (`staged::spread`).
            #[inline(always)] pub(crate) const fn spread_route(self) -> SpreadRoute { match self { $(Self::$name => SpreadRoute::$spread),+ } }
            /// The receiver a method call row takes (`staged::forms`).
            #[inline(always)] pub(crate) const fn method_receiver(self) -> MethodReceiver { match self { $(Self::$name => MethodReceiver::$receiver),+ } }
            /// The allocation a literal row makes (`staged::allocation`).
            #[inline(always)] pub(crate) const fn allocation_route(self) -> AllocationRoute { match self { $(Self::$name => AllocationRoute::$allocation),+ } }
            const GENERIC_STEPS: [Option<GenericStep>; Self::COUNT] = [$(opcodes!(@step $($step)?)),+];
            #[inline(always)] pub(crate) const fn generic_step(self) -> Option<GenericStep> { Self::GENERIC_STEPS[self as usize] }
            const OWNED_STEPS: [Option<OwnedStep>; Self::COUNT] = [$(opcodes!(@owned $($owned)?)),+];
            #[inline(always)] pub(crate) const fn owned_step(self) -> Option<OwnedStep> { Self::OWNED_STEPS[self as usize] }
            const VALUE_STEPS: [Option<ValueStep>; Self::COUNT] = [$(opcodes!(@value $($value)?)),+];
            #[inline(always)] pub const fn value_step(self) -> Option<ValueStep> { Self::VALUE_STEPS[self as usize] }
            #[cfg(feature = "native-execution")]
            pub fn native_semantic_entry(self) -> crate::NativeJsOperationEntry {
                match self {
                    $(Self::$name => crate::native_js_operation_entry::<{ Self::$name as usize }>),+
                }
            }
            const RESULT_LAYOUTS: [ResultLayout; Self::COUNT] = [$(
                opcodes!(@result $result)),+
            ];
            const CONTROL_FLOW_LAYOUTS: [ControlFlowLayout; Self::COUNT] = [$(
                opcodes!(@flow $($flow)?)),+
            ];
            const IMMEDIATE_LAYOUTS: [ImmediateLayout; Self::COUNT] = [$(
                opcodes!(@layout $layout)),+
            ];

            const OPERAND_LAYOUTS: [OperandLayout; Self::COUNT] = [$(
                opcodes!(@fields $a, $b, $c)),+
            ];
            const IMMEDIATE_ROLES: [ImmediateRole; Self::COUNT] = [$(
                opcodes!(@immediate $($immediate_role)?; $layout)),+
            ];
            const JS_DENOTATIONS: [JsDenotation; Self::COUNT] = [$(
                opcodes!(@js $($js_denotation)?)),+
            ];

            /// Whether the opcode's step may allocate or call guest code, so a collection may be due
            /// after it (`Effects::ALLOCATES`).
            #[inline(always)] pub fn may_allocate(self) -> bool {
                crate::staged::op_summary::effects_of_op(self).contains(Effects::ALLOCATES)
            }

            /// Whether the opcode's row may write a record of the heap (its effect class).
            #[inline(always)] pub fn writes_heap(self) -> bool {
                crate::staged::op_summary::effects_of_op(self).contains(Effects::WRITES_HEAP)
            }

            #[inline(always)] pub const fn immediate_layout(self) -> ImmediateLayout {
                Self::IMMEDIATE_LAYOUTS[self as usize]
            }

            #[inline]
            pub const fn result_layout(self) -> ResultLayout {
                Self::RESULT_LAYOUTS[self as usize]
            }

            #[inline(always)] pub const fn control_flow_layout(self) -> ControlFlowLayout {
                Self::CONTROL_FLOW_LAYOUTS[self as usize]
            }

            #[inline(always)] pub const fn field_layout(self, field: InstructionField) -> FieldLayout {
                Self::OPERAND_LAYOUTS[self as usize].field(field)
            }

            #[inline(always)] pub const fn immediate_role(self) -> ImmediateRole {
                Self::IMMEDIATE_ROLES[self as usize]
            }

            #[inline(always)] pub const fn js_denotation(self) -> JsDenotation {
                Self::JS_DENOTATIONS[self as usize]
            }

            #[inline(always)]
            pub(crate) const fn is_wide_marker(self) -> bool {
                matches!(self.immediate_role(), ImmediateRole::WideInstructionIndex)
            }

            #[inline(always)]
            pub const fn from_index(index: usize) -> Option<Self> {
                if index < Self::COUNT {
                    // SAFETY: `opcodes!` emits a contiguous repr(u16) enum.
                    Some(unsafe { std::mem::transmute::<u16, Self>(index as u16) })
                } else {
                    None
                }
            }
        }
    };
    (@layout $layout:ident) => { ImmediateLayout::$layout };
    (@result $result:ident) => { ResultLayout::$result };
    (@flow $flow:ident) => { ControlFlowLayout::$flow };
    (@flow) => { ControlFlowLayout::Fallthrough };
    (@fields $a:ident, $b:ident, $c:ident) => {
        OperandLayout { a: FieldLayout::$a, b: FieldLayout::$b, c: FieldLayout::$c }
    };
    (@immediate $role:ident; $layout:ident) => { ImmediateRole::$role };
    (@immediate $role:ident;) => { ImmediateRole::$role };
    (@immediate; $layout:ident) => { ImmediateRole::LayoutEncoded };
    (@immediate;) => { compile_error!("opcode must declare an immediate role or layout") };
    (@js $denotation:ident) => { JsDenotation::$denotation };
    (@js) => { JsDenotation::Unsupported };
    (@class $class:ident) => { Class::$class };
    (@staged None) => { None };
    (@staged $decoder:ident) => { Some(Decoder::$decoder) };
    (@step $step:ident) => { Some(GenericStep::$step) };
    (@step) => { None };
    (@owned $owned:ident) => { Some(OwnedStep::$owned) };
    (@owned) => { None };
    (@value $value:ident) => { Some(ValueStep::$value) };
    (@value) => { None };
    (@traits $($trait:ident)*) => { Traits::NONE $(.union(Traits::$trait))* };
}

/// The catalog's representative opcode of `$class`: the first entry whose class is `$class`. Each
/// class below names one row family, so tiers install and compare rows through these constants
/// and never spell an opcode.
macro_rules! representative {
    ($($name:ident => $class:ident),+ $(,)?) => {$(
        pub const $name: Op = {
            let mut index = 0;
            loop {
                match Op::from_index(index) {
                    Some(op) if matches!(op.class(), Class::$class) => break op,
                    Some(_) => index += 1,
                    None => panic!("the catalog names a row of this class"),
                }
            }
        };
    )+};
}

pub(crate) use binary::append_kept_source;

mod binary;
mod detached;
mod tier0;
#[allow(unused_imports)]
pub use detached::DetachedProgram;
#[cfg(feature = "native-execution")]
mod native_metadata;
#[cfg(feature = "native-execution")]
pub use native_metadata::NativeProgramNamespace;
mod chunk_append;
pub(crate) use chunk_append::{ChunkDelta, SiteCount, TableLengths};
mod closure_reads;
pub(crate) use binary::{LoadEncoding, LoadRecords};
pub(crate) use closure_reads::{ClosureReads, EnvironmentDemand, FunctionReadFacts, MakerReads};
mod disassemble;
mod flow_view;
pub(crate) use flow_view::used_registers;
mod operands;
mod iterator_window;
pub use iterator_window::IteratorWindow;
mod validate;
pub use operands::{
    ConstructArguments, FieldBase, FieldLookup, LOOP_WINDOW_LEN, LoopWindow, Operand, OperandKind, OperandRef, REGISTER_MASK,
    RegisterWindow, SET_THIS_REGISTER,
};
mod this_reads;
pub mod unfold;
#[allow(unused_imports)]
pub use this_reads::activation_reads_this;
mod written_once;

pub(crate) use crate::staged::effects::Effects;
#[path = "bytecode/layouts.rs"]
mod layouts;
pub use layouts::*;

#[path = "bytecode/operand_layouts.rs"]
mod operand_layouts;
pub use operand_layouts::*;

#[path = "bytecode/opcode_rows.rs"]
mod opcode_rows;
#[path = "bytecode/operator_rows.rs"]
mod operator_rows;
pub use opcode_rows::*;
pub use operator_rows::{
    BINARY_ARITHMETIC, BINARY_BITWISE, BINARY_RELATION, DECREMENT, INC_DEC, UNARY,
};

#[path = "bytecode/declarations.rs"]
mod declarations;
pub use declarations::*;

#[path = "bytecode/function_kind.rs"]
mod function_kind;
pub use function_kind::*;

#[path = "bytecode/function.rs"]
mod function;
pub use function::*;

#[path = "bytecode/function_slots.rs"]
mod function_slots;
pub use function_slots::*;

#[path = "bytecode/derived_facts.rs"]
mod derived_facts;
pub use derived_facts::*;

#[path = "bytecode/constant_fields.rs"]
mod constant_fields;
pub use constant_fields::*;

/// The wide instruction of `packed`: its wide-table entry where it is wide, else itself.
#[inline]
pub(crate) fn widen(packed: Instr, wide: &[WideInstruction]) -> WideInstruction {
    if packed.is_wide() {
        wide[packed.wide_index()]
    } else {
        packed.as_wide()
    }
}

/// The wide-table entry that the wide packed instruction `packed` names, for a writer of the entry.
#[inline]
pub(crate) fn wide_entry_mut(wide: &mut [WideInstruction], packed: Instr) -> &mut WideInstruction {
    &mut wide[packed.wide_index()]
}

#[path = "bytecode/activation_shapes.rs"]
mod activation_shapes;
pub(crate) use activation_shapes::*;

#[path = "bytecode/initializer_scan.rs"]
mod initializer_scan;
use initializer_scan::*;

#[path = "bytecode/forwarding_shapes.rs"]
mod forwarding_shapes;
use forwarding_shapes::*;

#[path = "bytecode/function_globals.rs"]
mod function_globals;

#[path = "bytecode/function_locals.rs"]
mod function_locals;

#[path = "bytecode/function_activation.rs"]
mod function_activation;

#[path = "bytecode/function_calls.rs"]
mod function_calls;

#[path = "bytecode/function_forwarding.rs"]
mod function_forwarding;

#[path = "bytecode/function_scopes.rs"]
mod function_scopes;

#[path = "bytecode/binding_sites.rs"]
mod binding_sites;
pub use binding_sites::*;

#[path = "bytecode/site_records.rs"]
mod site_records;
pub use site_records::*;

#[path = "bytecode/source_text.rs"]
mod source_text;
pub use source_text::*;

#[path = "bytecode/source_layout.rs"]
mod source_layout;
pub use source_layout::*;

#[path = "bytecode/program_source.rs"]
mod program_source;
pub use program_source::*;

#[path = "bytecode/residual_program.rs"]
mod residual_program;
pub use residual_program::*;

#[path = "bytecode/code_buffer.rs"]
mod code_buffer;
mod conditions;
pub(crate) use code_buffer::locals_to_environment;
pub use code_buffer::{CallResult, CodeBuffer, Operations, Pc, Window};
pub use conditions::{ConditionCompiler, ConditionExits, Test};
#[path = "bytecode/program_builder.rs"]
mod program_builder;
pub use program_builder::*;

#[path = "bytecode/residual_records.rs"]
mod residual_records;

#[path = "bytecode/residual_queries.rs"]
mod residual_queries;

#[path = "bytecode/arrow_chains.rs"]
mod arrow_chains;
pub use arrow_chains::*;

#[cfg(test)]
mod tests;
