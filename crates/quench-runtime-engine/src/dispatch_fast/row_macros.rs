//! Row macros: the `staged` row definitions the lane handlers are generated from.

/// The `LaneRow` of a handler: the handler with the kind that names its row
/// (`quench_runtime::vm::engine_types::RowKind::of`), the row's name and the values of its const
/// parameters. The one way a record takes a handler (`set_row`, `set_record_row`).
///
/// - `lane_row!(generated_row; OP, ACC, FLAG)`: an instance of a sharded family macro.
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

/// The handler of opcode `$op`'s generated row at accumulator field `$acc` and site fact `$flag`
/// (`lane_frame::generated_row_handler`), chosen at compile time so each use names one shard's instance.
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

macro_rules! generated_row {
    ($op:expr, $acc:expr, $flag:expr) => {
        const {
            crate::dispatch_fast::lane_frame::generated_row_handler::<{ $op }, { $acc }, { $flag }>(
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
            by_leaf!($leaf, |L| crate::dispatch_fast::lane_return_one_op::<L>(
                cx, window, value
            ))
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
        if let Some(resumed) = by_leaf!(
            $leaf,
            |L| crate::dispatch_fast::complete_past_op_in_lane::<L>(cx, value)
        ) {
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
/// `$leaf`, whose constant is an int32 where `$int32` (`returning_operator_row`): its RETURN parameter is
/// `operator_return_code($op, $leaf)`, which its miss body (`returning_operator_miss_of`) completes.
macro_rules! returning_operator_row_of {
    ($op:expr, $leaf:expr, $int32:expr) => {
        lane_row!(
            returning_operator_row::<
                { quench_runtime::bytecode::BINARY_ROW as u16 },
                { $op as u8 },
                { $leaf },
                { $int32 },
                { operator_return_code($op as u8, $leaf) },
            >;
            quench_runtime::bytecode::BINARY_ROW as u16,
            $op as u8,
            $leaf,
            $int32,
            operator_return_code($op as u8, $leaf)
        )
    };
}

/// The arithmetic operators the lane decides per operator (`lane_operator`,
/// `returning_operator_miss`): `$pick!(OPERATOR)` of `$operator`'s, else `None`; or with
/// `all`, the array of every operator's `$pick!`.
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
    (all $pick:ident) => {
        arithmetic_operators!(@with arithmetic_all ($pick))
    };
    ($operator:expr, $pick:ident) => {
        arithmetic_operators!(@with arithmetic_match ($operator, $pick))
    };
}

/// The relational operators a returning constant-right `Binary` decides per operator
/// (`returning_operator_row`, its Number relation): `$pick!(OPERATOR)` of `$operator`'s, else
/// `None`; or with `all`, the array of every operator's `$pick!`. Their miss is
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
    (all $pick:ident) => {
        relation_operators!(@with arithmetic_all ($pick))
    };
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

#[cfg(feature = "lane")]
macro_rules! arithmetic_all {
    ($pick:ident; $($op:ident),*) => {
        [$($pick!($op)),*]
    };
}

/// The records a leaf's return forms, per leaf form, for `specialize_leaf_returns`.
#[cfg(feature = "lane")]
macro_rules! forms {
    ($leaf:expr) => {{
        // A constant right operand's record keeps its operator in the operand (`specialize_returning_operator`),
        // so its operator's row decodes it; a register right operand is a `returning_row`.
        macro_rules! pick {
            ($op:expr) => {
                [
                    (returning_operator_row_of!($op, NOT_LEAF, true), returning_operator_row_of!($op, $leaf, true)),
                    (returning_operator_row_of!($op, NOT_LEAF, false), returning_operator_row_of!($op, $leaf, false)),
                ]
            };
        }
        let returns = [
            (return_row!(quench_runtime::bytecode::RETURN_ROW, returning_code(RETURN_KIND, NOT_LEAF)),
                return_row!(quench_runtime::bytecode::RETURN_ROW, returning_code(RETURN_KIND, $leaf))),
            (return_row!(quench_runtime::bytecode::RETURN_ROW, returning_code(CONSTANT_KIND, NOT_LEAF)),
                return_row!(quench_runtime::bytecode::RETURN_ROW, returning_code(CONSTANT_KIND, $leaf))),
            (returning_row_of!(quench_runtime::bytecode::UNARY_ROW, RETURNING_UNARY, NOT_LEAF),
                returning_row_of!(quench_runtime::bytecode::UNARY_ROW, RETURNING_UNARY, $leaf)),
            (returning_row_of!(quench_runtime::bytecode::BINARY_ROW, RETURNING_BINARY, NOT_LEAF),
                returning_row_of!(quench_runtime::bytecode::BINARY_ROW, RETURNING_BINARY, $leaf)),
            (lane_row!(row_returning_field_first::<NOT_LEAF>; NOT_LEAF), lane_row!(row_returning_field_first::<{ $leaf }>; $leaf)),
            (lane_row!(row_returning_field_miss::<NOT_LEAF>; NOT_LEAF), lane_row!(row_returning_field_miss::<{ $leaf }>; $leaf)),
            (lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, returning_site(true, NOT_LEAF)),
                lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, returning_site(true, { $leaf }))),
            (lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, returning_site(false, NOT_LEAF)),
                lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, returning_site(false, { $leaf }))),
            (returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD, NOT_LEAF),
                returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD, $leaf)),
            (returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_OWN, NOT_LEAF),
                returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_OWN, $leaf)),
            (returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_POLYMORPHIC, NOT_LEAF),
                returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_POLYMORPHIC, $leaf)),
            (returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_HOLDER, NOT_LEAF),
                returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_HOLDER, $leaf)),
            (returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_INHERITED, NOT_LEAF),
                returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_INHERITED, $leaf)),
            (returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_NESTED, NOT_LEAF),
                returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_NESTED, $leaf)),
            (returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_PRIVATE, NOT_LEAF),
                returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_PRIVATE, $leaf)),
            (returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_GETTER, NOT_LEAF),
                returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_GETTER, $leaf)),
        ];
        returns.into_iter().chain(arithmetic_operators!(all pick).into_iter().flatten())
            .chain(relation_operators!(all pick).into_iter().flatten()).collect::<Vec<(LaneRow, LaneRow)>>()
    }};
}
