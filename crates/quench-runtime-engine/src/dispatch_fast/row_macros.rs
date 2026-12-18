//! Row macros: the `staged` row definitions the lane handlers are generated from.

/// The `LaneRow` of a handler: the handler with the kind that names its row
/// (`quench_runtime::vm::engine_types::RowKind::of`), the row's name and the values of its const
/// parameters. The one way a record takes a handler (`set_row`, `set_record_row`).
///
/// - `lane_row!(generated_row; OP, ACC, FLAG, TYPED)`: an instance of a sharded family macro.
/// - `lane_row!(exit_lane)`, `lane_row!(path::jump_row_impl::<OP, TAKEN>; OP, TAKEN)`: a handler
///   function, its name the kind's, its const parameters listed after `;`.
macro_rules! lane_row {
    ($family:ident ; $($param:expr),+ $(,)?) => {
        const {
            quench_runtime::vm::engine_types::LaneRow::new(
                $family!($($param),+) as *const (),
                quench_runtime::vm::engine_types::RowKind::of(
                    stringify!($family),
                    &[$(($param) as u64),+],
                ),
            )
        }
    };
    ($path:path $(; $($param:expr),+ $(,)?)?) => {
        const {
            quench_runtime::vm::engine_types::LaneRow::new(
                $path as crate::dispatch_fast::Handler as *const (),
                quench_runtime::vm::engine_types::RowKind::of_path(
                    stringify!($path),
                    &[$($(($param) as u64),+)?],
                ),
            )
        }
    };
}

/// The instance of `row_jump` with these const parameters (`sharded_handler!`).
macro_rules! row_jump {
    ($($param:expr),+ $(,)?) => {
        const { crate::dispatch_fast::lane_frame::row_jump_handler::<$({ $param }),+>() }
    };
}

/// The instance of `protocol_row` with these const parameters (`sharded_handler!`).
macro_rules! protocol_row {
    ($($param:expr),+ $(,)?) => {
        const { crate::dispatch_fast::lane_frame::protocol_row_handler::<$({ $param }),+>() }
    };
}

/// The protocol row of opcode `$op` at the miss `protocol_family::$family | protocol_misses::$module::$code`
/// (`protocol_row`'s `ACC_NONE` record, completed by the family's table).
macro_rules! family_row {
    ($op:expr, $family:ident, $module:ident :: $code:ident) => {
        lane_row!(protocol_row; $op as u16, ACC_NONE, protocol_family::$family | protocol_misses::$module::$code as u16)
    };
}

/// The instance of `returning_row` with these const parameters (`sharded_handler!`).
macro_rules! returning_row {
    ($($param:expr),+ $(,)?) => {
        const { crate::dispatch_fast::lane_frame::returning_row_handler::<$({ $param }),+>() }
    };
}

/// The instance of `fused_rows` with these const parameters (`sharded_handler!`).
macro_rules! fused_rows {
    ($($param:expr),+ $(,)?) => {
        const { crate::dispatch_fast::lane_frame::fused::fused_rows_handler::<$({ $param }),+>() }
    };
}

/// The instance of `chain_rows` with these const parameters (`sharded_handler!`).
macro_rules! chain_rows {
    ($($param:expr),+ $(,)?) => {
        const { crate::dispatch_fast::lane_frame::fused::chain_rows_handler::<$({ $param }),+>() }
    };
}

/// The handler of opcode `$op`'s generated row at accumulator field `$acc`, site fact `$flag` and key
/// rule `$typed` (`lane_frame::generated_row_handler`), chosen at compile time so each use names one
/// shard's instance. `$typed` is the `TYPED` of the row's program (`KeyRule::TypedValue`).
macro_rules! generated_row {
    ($op:expr, $acc:expr, $flag:expr, $typed:expr) => {
        const {
            crate::dispatch_fast::lane_frame::generated_row_handler::<{ $op }, { $acc }, { $flag }, { $typed }>(
            )
        }
    };
}

/// `body` with `$l` the const leaf form `leaf` names (`LeafForm`, 0..=4), chosen by `if const` so a
/// const generic argument can name a leaf form a const expression computes.
macro_rules! by_leaf {
    ($leaf:expr, |$l:ident| $body:expr) => {{
        if const { $leaf == 0 } {
            const $l: u8 = 0;
            $body
        } else if const { $leaf == 1 } {
            const $l: u8 = 1;
            $body
        } else if const { $leaf == 2 } {
            const $l: u8 = 2;
            $body
        } else if const { $leaf == 3 } {
            const $l: u8 = 3;
            $body
        } else {
            const $l: u8 = 4;
            $body
        }
    }};
}

/// Return `value` from the record `ip` as `Return` would: one op (`lane_return_one_op`), else the
/// activation's completion past its op (`complete_past_op_in_lane`), else the frame's return.
macro_rules! lane_return_value {
    ($cx:expr, $ip:expr, $value:expr) => {
        lane_return_value!($cx, $ip, $value, NOT_LEAF)
    };
    ($cx:expr, $ip:expr, $value:expr, $leaf:expr) => {{
        let (cx, ip, value): (*mut LaneContext, Ip, Value) = ($cx, $ip, $value);
        let window = Registers(unsafe { vm(cx) }.lane_stack.plain.registers.get());
        if let Some((registers, next)) =
            (const { crate::dispatch_fast::select_return_one_op($leaf) })(cx, window, value)
        {
            next!(
                cx,
                registers,
                next,
                Carried {
                    memory: MemoryView::script(cx),
                    integers: quench_runtime::value::IntegerEncoding::TAG,
                    acc: Slot::of(Value::UNDEFINED)
                }
            )
        }
        if let Some(resumed) =
            (const { crate::dispatch_fast::select_complete_past_op($leaf) })(cx, value)
        {
            resume!(cx, resumed)
        }
        resume!(
            cx,
            crate::dispatch_fast::return_value_general_in_lane(cx, ip, value)
        );
    }};
}

/// The protocol row of a return record of opcode `$op` whose RETURN parameter code is `$code`
/// (`protocol_misses::returning_code`): the record runs its staged row, then its miss body.
macro_rules! return_row {
    ($op:expr, $code:expr) => {
        lane_row!(protocol_row; $op as u16, ACC_NONE, protocol_family::RETURN | ($code as u16))
    };
}

/// The lane row of a returning record of opcode `$op` of kind `$kind` at leaf form `$leaf`
/// (`returning_row`): its RETURN parameter is `returning_code($kind, $leaf)`, which its miss body
/// (`returning_miss` of `$kind`) completes.
macro_rules! returning_row_of {
    ($op:expr, $kind:expr, $leaf:expr) => {
        lane_row!(
            returning_row;
            $op as u16,
            $leaf,
            protocol_family::RETURN | (returning_code($kind, $leaf) as u16)
        )
    };
}

/// The lane row of a returning constant-right `Binary` of arithmetic operator `$op` at leaf form
/// `$leaf`, whose constant is an int32 where `$int32` (`returning_operator_row`), each keyed by its canonical
/// form (`operator_leaf_key`, `operator_int32_key`); its miss body (`returning_operator_miss_of`) completes.
macro_rules! returning_operator_row_of {
    ($op:expr, $leaf:expr, $int32:expr) => {
        lane_row!(
            returning_operator_row::<
                { quench_runtime::bytecode::index::BINARY as u16 },
                { $op as u8 },
                { operator_leaf_key($leaf) },
                { operator_int32_key($op as u8, $int32) },
            >;
            quench_runtime::bytecode::index::BINARY as u16,
            $op as u8,
            operator_leaf_key($leaf),
            operator_int32_key($op as u8, $int32)
        )
    };
}

/// The arithmetic operators the lane decides per operator (`returning_operator_miss`):
/// `$pick!(OPERATOR)` for the selected arithmetic operator, otherwise `None`.
macro_rules! arithmetic_operators {
    (@with $form:ident ($($args:tt)*)) => {{
        use quench_runtime::vm::operations::{
            ADDITION, BINARY_OP_EXACT_ADD, BINARY_OP_EXACT_MUL, BINARY_OP_EXACT_SUB,
            BINARY_OP_FLOAT_DIV, BINARY_OP_FLOOR_REMAINDER, BINARY_OP_INT64_AND,
            BINARY_OP_INT64_OR, BINARY_OP_INT64_XOR, BITWISE_AND, BITWISE_OR, BITWISE_XOR,
            DIVISION, MULTIPLICATION, REMAINDER, SHIFT_LEFT, SHIFT_RIGHT, SHIFT_RIGHT_ZERO_FILL,
            SUBTRACTION,
        };
        $form!($($args)*; ADDITION, SUBTRACTION, MULTIPLICATION, DIVISION, REMAINDER, SHIFT_LEFT,
            SHIFT_RIGHT, SHIFT_RIGHT_ZERO_FILL, BITWISE_OR, BITWISE_XOR, BITWISE_AND,
            BINARY_OP_EXACT_ADD, BINARY_OP_EXACT_SUB, BINARY_OP_EXACT_MUL, BINARY_OP_FLOAT_DIV,
            BINARY_OP_FLOOR_REMAINDER, BINARY_OP_INT64_AND, BINARY_OP_INT64_OR,
            BINARY_OP_INT64_XOR)
    }};
    ($operator:expr, $pick:ident) => {
        arithmetic_operators!(@with arithmetic_match ($operator, $pick))
    };
}

/// The relational operators a returning constant-right `Binary` decides per operator
/// (`returning_operator_row`, its Number relation): `$pick!(OPERATOR)` of `$operator`'s, else
/// `None`. Their miss is
/// `returning_relation_miss` (`returning_operator_miss_of`).
macro_rules! relation_operators {
    (@with $form:ident ($($args:tt)*)) => {{
        use quench_runtime::vm::operations::binary_operator as operator;
        const EQUALITY: u32 = operator::Equality;
        const INEQUALITY: u32 = operator::Inequality;
        const STRICT_EQUALITY: u32 = operator::StrictEquality;
        const STRICT_INEQUALITY: u32 = operator::StrictInequality;
        const LESS_THAN: u32 = operator::LessThan;
        const LESS_EQUAL: u32 = operator::LessEqualThan;
        const GREATER_THAN: u32 = operator::GreaterThan;
        const GREATER_EQUAL: u32 = operator::GreaterEqualThan;
        $form!($($args)*; EQUALITY, INEQUALITY, STRICT_EQUALITY, STRICT_INEQUALITY, LESS_THAN, LESS_EQUAL, GREATER_THAN,
            GREATER_EQUAL)
    }};
    ($operator:expr, $pick:ident) => {
        relation_operators!(@with arithmetic_match ($operator, $pick))
    };
}

macro_rules! arithmetic_match {
    ($operator:expr, $pick:ident; $($op:ident),*) => {
        match $operator {
            $($op => Some($pick!($op)),)*
            _ => None,
        }
    };
}

/// One declaration orders both the ordinary return kinds and every leaf's replacement rows.
/// Expand both operator families into the same array so its length is inferred from the rows.
#[cfg(feature = "lane")]
macro_rules! leaf_return_rows {
    ($leaf:expr) => {
        arithmetic_operators!(@with leaf_return_rows (@arithmetic $leaf))
    };
    (@arithmetic $leaf:expr; $($arithmetic:ident),*) => {
        relation_operators!(@with leaf_return_rows (@rows $leaf; $($arithmetic),*))
    };
    (@rows $leaf:expr; $($arithmetic:ident),*; $($relation:ident),*) => {
        [
            return_row!(quench_runtime::bytecode::RETURN_ROW, returning_code(RETURN_KIND, $leaf)),
            lane_row!(return_miss::<{ $leaf }>; { $leaf }),
            return_row!(quench_runtime::bytecode::RETURN_ROW, returning_code(CONSTANT_KIND, $leaf)),
            returning_row_of!(quench_runtime::bytecode::index::UNARY, RETURNING_UNARY, $leaf),
            returning_row_of!(quench_runtime::bytecode::index::BINARY, RETURNING_BINARY, $leaf),
            lane_row!(row_returning_field_first::<{ $leaf }>; $leaf),
            lane_row!(row_returning_field_miss::<{ $leaf }>; $leaf),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, returning_site(true, { $leaf }), false),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, returning_site(false, { $leaf }), false),
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD, $leaf),
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_OWN, $leaf),
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_POLYMORPHIC, $leaf),
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_HOLDER, $leaf),
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_INHERITED, $leaf),
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_NESTED, $leaf),
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_PRIVATE, $leaf),
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_GETTER, $leaf),
            $(
                returning_operator_row_of!($arithmetic, $leaf, true),
                returning_operator_row_of!($arithmetic, $leaf, false),
            )*
            $(
                returning_operator_row_of!($relation, $leaf, true),
                returning_operator_row_of!($relation, $leaf, false),
            )*
        ]
    };
}

/// The `room` and `no_room` methods of an `ActivationCall` impl over a `LaneActivation`: the admission words of
/// the activation's room and the frame a call without room grows into (`LaneActivation::room_in_lane`).
macro_rules! lane_room_calls {
    () => {
        fn room(&mut self, _stage: &mut Concrete<Arenas>, argc: u16) -> [(u64, u64); 2] {
            self.room_in_lane(argc)
        }

        fn no_room(&mut self, argc: u16) -> Ip {
            self.no_room_in_lane(argc)
        }
    };
}

/// `$instance!(N)` for the argument count `$argc`, where `N` is each count the rows name as an instance of
/// their own (0 to 4), and `$other` for any other count.
macro_rules! by_argc {
    ($argc:expr, $instance:ident, $other:expr) => {
        match $argc {
            0 => $instance!(0),
            1 => $instance!(1),
            2 => $instance!(2),
            3 => $instance!(3),
            4 => $instance!(4),
            _ => $other,
        }
    };
}
