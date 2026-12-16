//! Meaning queries: what the staged rows say `op` does, one query per meaning a tier lowers.

use super::*;

/// Declares a family of queries, one row each, by what the row asks of its opcode or record: `op V` the opcode
/// `Op::V`, `class V` its catalog class `Class::V`, `traits T` its trait `Traits::T`, `method m` the opcode's
/// predicate `m()`, `operation P` a decoded `Operation` matching the pattern `P`, and `performed as_x` the record
/// whose performed operation `as_x` reads. Each row's attributes (docs, `#[inline]`) are the row's own.
macro_rules! op_predicates {
    (op { $($(#[$m:meta])* $vis:vis $name:ident = $v:ident),* $(,)? }) => {
        $($(#[$m])* #[inline] $vis const fn $name(op: Op) -> bool { matches!(op, Op::$v) })*
    };
    (class { $($(#[$m:meta])* $vis:vis $name:ident = $v:ident),* $(,)? }) => {
        $($(#[$m])* #[inline] $vis const fn $name(op: Op) -> bool {
            matches!(op.class(), crate::bytecode::Class::$v)
        })*
    };
    (traits { $($(#[$m:meta])* $vis:vis $name:ident = $v:ident),* $(,)? }) => {
        $($(#[$m])* #[inline] $vis const fn $name(op: Op) -> bool { op.traits().has(Traits::$v) })*
    };
    (method { $($(#[$m:meta])* $vis:vis $name:ident = $f:ident),* $(,)? }) => {
        $($(#[$m])* #[inline] $vis const fn $name(op: Op) -> bool { op.$f() })*
    };
    (operation { $($(#[$m:meta])* $vis:vis $name:ident = $pat:pat),* $(,)? }) => {
        $($(#[$m])* $vis fn $name<W, P>(operation: Option<&Operation<W, P>>) -> bool {
            operation.is_some_and(|op| matches!(op, $pat))
        })*
    };
    (performed { $($(#[$m:meta])* $vis:vis $name:ident = $as:ident),* $(,)? }) => {
        $($(#[$m])* $vis fn $name(instruction: WideInstruction) -> bool {
            performed(instruction).is_some_and(|op| op.$as().is_some())
        })*
    };
}
pub(crate) use op_predicates;

op_predicates! {
    op {
        /// Reads a named field (`GetField`).
        pub reads_named_field = GetField,
        /// Reads an element by index (`GetIndex`).
        pub reads_element = GetIndex,
        /// Stores an element by index (`SetIndex`).
        pub writes_element = SetIndex,
        /// Computes a binary operator of two registers (`Binary`).
        pub computes_binary = Binary,
        /// Computes a unary operator (`Unary`).
        pub computes_unary = Unary,
        /// Defines a register from a constant (`LoadConst`).
        pub loads_constant = LoadConst,
        /// Converts a value to a Number (`ToNumeric`).
        pub converts_numeric = ToNumeric,
        /// Increments or decrements a Number (`IncDec`).
        pub increments = IncDec,
        /// Makes a call (`Call`).
        pub calls = Call,
        /// Makes a call of an argument array (`CallArray`).
        pub calls_array = CallArray,
        /// Continues at the jump target (`Jump`).
        pub jumps = Jump,
        /// Reads a captured slot (`LoadCapture`).
        pub reads_capture = LoadCapture,
        /// Reads a binding by name (`LoadName`).
        pub reads_name = LoadName,
        /// Reads an environment slot (`LoadEnvLocal`).
        pub reads_environment_slot = LoadEnvLocal,
        /// Defines an element of an array literal (`DefineArrayElement`).
        pub defines_array_element = DefineArrayElement,
        /// Refuses `null` and `undefined` (`RequireObjectCoercible`).
        pub requires_object_coercible = RequireObjectCoercible,
        /// Writes `this` as a field (`SetThisField`).
        pub writes_this_field = SetThisField,
        /// Clones the environment of an iteration (`CloneEnv`).
        pub clones_environment = CloneEnv,
        /// Stores a captured slot (`StoreCapture`).
        pub writes_capture = StoreCapture,
        /// Jumps on a falsy register (`JumpFalse`).
        pub jumps_when_false = JumpFalse,
        /// Does nothing (`Nop`): a marker that a lane skips.
        pub does_nothing = Nop,
        /// Stores a function's `var` binding (`StoreVarBinding`), a store to its slot where the function is nested.
        pub stores_var_binding = StoreVarBinding,
        /// Reads `this` (`LoadThis`).
        pub loads_this = LoadThis,
        /// Makes a call through a method site (`CallMethod`), whose callee is a property of its receiver.
        pub calls_method_site = CallMethod,
        /// Computes a Wasm f64 unary operator (`WasmF64Unary`).
        pub wasm_f64_unary = WasmF64Unary,
        /// Binds the instance a Wasm function runs in (`WasmInstanceBinding`).
        pub wasm_instance_binding = WasmInstanceBinding,
        /// Awaits a value (`Await`).
        pub awaits = Await,
        /// Constructs an object (`Construct`).
        pub constructs = Construct,
        /// Selects a case by a string (`StringCaseIndex`).
        pub selects_string_case = StringCaseIndex,
        /// Stores an environment slot (`StoreEnvLocal`).
        pub writes_environment_slot = StoreEnvLocal,
        /// Checks an iterator result object (`RequireIteratorResult`).
        pub requires_iterator_result = RequireIteratorResult,
    }
}

op_predicates! {
    op {
        /// Whether `op` is a conditional jump whose row answers its control edge from a comparison of
        /// two operands (`Operation::CompareJump`): a jump the lane runs as its generated row.
        pub compare_jump = JumpBinaryFalse,
        /// Whether `op` is a Wasm branch table (`Operation::BranchTable`): a jump the lane runs as its
        /// generated row, whose edge is the entry its index picks (`Edge::Entry`).
        pub wasm_branch_table = WasmBranchTable,
        /// Whether `op` is a Wasm SIMD operator (`WasmSimd`) on the lane's vector registers.
        pub wasm_simd = WasmSimd,
        /// Whether `op` is a Wasm `i8x16.shuffle` (`WasmSimdShuffle`), whose lane indices are its constant.
        pub wasm_simd_shuffle = WasmSimdShuffle,
        /// Whether `op` is a Wasm effective address (`WasmMemoryAddress`) of the function's memory.
        pub wasm_memory_address = WasmMemoryAddress,
        /// Whether `op` is a generic Wasm memory load (`WasmMemoryLoad`) of the function's memory.
        pub wasm_memory_load = WasmMemoryLoad,
        /// Whether `op` is a generic Wasm memory store (`WasmMemoryStore`) of the function's memory.
        pub wasm_memory_store = WasmMemoryStore,
    }
}

op_predicates! {
    traits {
        /// Accesses an element through its object register as an indexed receiver (`GetIndex`,
        /// `SetIndex`, `RequireObjectCoercible`).
        pub indexes_receiver = INDEXED_RECEIVER,
        /// Computes an arithmetic binary operator (`Binary`, `NumericAdd`, `NumericMultiply`).
        pub computes_arithmetic = ARITHMETIC_BINARY,
        /// Makes an ordinary call (`Call`, `CallArray`).
        pub calls_ordinary = ORDINARY_CALL,
        /// Accesses a local slot of its frame or its environment: a load, a store or an initialization
        /// (`LoadLocal`, `LoadLocalPlain`, `LoadEnvLocal`, `StoreLocal`, `StoreLocalPlain`, `StoreEnvLocal`,
        /// `InitializeTdz`).
        pub accesses_local_slot = ACCESSES_LOCAL_SLOT,
        /// Stores a local slot of its frame or its environment (`StoreLocal`, `StoreLocalPlain`, `StoreEnvLocal`).
        pub stores_local_slot = STORES_LOCAL_SLOT,
        /// Loads or stores an environment slot (`LoadEnvLocal`, `StoreEnvLocal`).
        pub addresses_environment_slot = ENV_LOCAL_ACCESS,
        /// Makes a call through its callee register with its arguments positional (`Call`) or forwarded
        /// from the caller's `arguments` (`CallForwardingArguments`).
        pub(crate) calls_positional = CALLS_POSITIONAL,
        /// Makes a call in any form that is not a construction (`Call`, `CallArray`, `CallSpread`,
        /// `CallForwardingArguments`, `CallMethod`).
        pub(crate) makes_call = MAKES_CALL,
    }
}

op_predicates! {
    class {
        /// The construction family (`Class::Construct`).
        pub construction_family = Construct,
        /// The call family (`Class::Call`).
        pub call_family = Call,
        /// The argument-array call family (`Class::CallArray`).
        pub call_array_family = CallArray,
        /// The spread call family (`Class::CallSpread`).
        pub call_spread_family = CallSpread,
        /// The known-callee call family (`Class::CallKnown`).
        pub known_call_family = CallKnown,
        /// The forwarding-arguments call family (`Class::CallForwardingArguments`).
        pub forwarded_call_family = CallForwardingArguments,
        /// The return family (`Class::Return`).
        pub return_family = Return,
        /// The private field definition family (`Class::DefinePrivateField`).
        pub private_field_definition_family = DefinePrivateField,
        /// The private name marking family (`Class::MarkPrivateName`).
        pub private_name_family = MarkPrivateName,
        /// The private brand check family (`Class::CheckPrivate`).
        pub private_check_family = CheckPrivate,
        /// The private `in` family (`Class::PrivateIn`).
        pub private_in_family = PrivateIn,
        /// The named field read family (`Class::GetField`).
        pub field_read_family = GetField,
        /// The element read family (`Class::GetIndex`).
        pub element_read_family = GetIndex,
        /// The element write family (`Class::SetIndex`).
        pub element_write_family = SetIndex,
        /// The property record definition family (`Class::DefinePropertyRecord`).
        pub property_record_family = DefinePropertyRecord,
        /// The field definition family (`Class::DefineField`).
        pub field_definition_family = DefineField,
        /// The data property copy family (`Class::CopyDataProperties`).
        pub copy_properties_family = CopyDataProperties,
        /// The property delete family (`Class::Delete`).
        pub delete_family = Delete,
        /// The constant array family (`Class::MakeConstArray`).
        pub const_array_family = MakeConstArray,
        /// The object pair family (`Class::MakeObject2`).
        pub object_pair_family = MakeObject2,
        /// The super constant array pair family (`Class::SuperConstArrayObject2`).
        pub super_const_array_family = SuperConstArrayObject2,
        /// The object literal family (`Class::MakeObjectLiteral`).
        pub object_literal_family = MakeObjectLiteral,
        /// The unary operator family (`Class::Unary`).
        pub unary_family = Unary,
        /// The binary operator family (`Class::Binary`).
        pub binary_family = Binary,
        /// The unconditional jump family (`Class::Jump`).
        pub jump_family = Jump,
    }
}

op_predicates! {
    method {
        /// Whether `op` is a binary record a leaf admits with register or constant operands (`LEAF_BINARY`).
        pub leaf_binary_operation = is_leaf_binary,
        /// Whether `op`'s record holds its i64 and f64 operands and result as raw machine words (the
        /// `*Raw` Wasm classes, `compile::liveness::raw_webs`, and a raw i64 return). Its row reads and
        /// writes those registers as they are (`WasmFrame::raw_read`, `WasmFrame::raw_write`): no tag check and
        /// no boxing, so a word a tag claims is an ordinary operand.
        pub raw_representation = holds_raw_words,
        /// Stores a field of an object (the catalog's field stores).
        pub stores_field = is_field_store,
        /// The local read family (`Class::LoadLocal`, `Class::LoadLocalPlain`).
        pub local_read_family = loads_frame_local,
        /// The Wasm register-fill and instance-binding family (`Class::WasmFillRegisters`, `Class::WasmInstanceBinding`).
        pub wasm_setup_family = is_wasm_setup,
    }
}

/// Whether `op` is a leaf record that only moves or computes an immediate value, or a branch a
/// leaf may hold (the catalog's `LEAF_VALUE` and `LEAF_JUMP` traits).
#[inline]
pub const fn leaf_value_or_jump(op: Op) -> bool {
    op.is_leaf_value() || op.is_leaf_jump()
}

