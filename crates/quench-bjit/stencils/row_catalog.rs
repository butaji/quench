//! The row catalog's macros, and the list of every Number row kind and heap row the b-jit library names,
//! once, in the order their codes are numbered. `catalog!` hands the list to a consumer macro. `row_catalog!`
//! emits either the heap rows' codes (`names`, `row_names.rs`) or the kinds' codes and `HEAP_TABLES`
//! (`tables`, `row_tables.rs`); the runtime's `heap_code_match!` (`base_rows.rs`) reads each heap row's
//! catalog line. Each crate mounts this file once at its root (`#[macro_use]`) before its modules, and
//! `heap_row_list.rs` (the heap rows' lines, `heap_rows!`) beside it.
//!
//! A heap row is one line in `heap_row_list.rs`: `NAME: uses(dst, a, b, entry) twin: TWIN,` where `dst`, `a`, `b` are the `Slot`s its
//! operands range over and `entry` is its `Entry` mode, and `x COUNT` makes a family of `COUNT` codes
//! that share the line (a typed kind family). A Number kind is `NAME twin: TWIN,`. `TWIN` is required: the C
//! kernel the row is measured against, `kernel(name)` (an `ops.c` registry name, `c_twin::CKernel`), or
//! `none("reason")`; a line without it matches no arm of any consumer (S1.17, TOD-2193). `reserve N` skips N codes no row holds. Rows are listed in
//! chunks, each a `[END TABLE: ...]`, because the positional values chain through the chunks and a
//! single macro expansion over every row would nest deeper than the default recursion limit.
//! Adding a heap row: one line in `heap_row_list.rs` naming its variant (`= Heap::X`). `Heap::code` in `runtime base_rows.rs`
//! expands these lines (`heap_code_of!`).

/// Numbers the listed codes consecutively from 0, in the listed order: each `NAME` becomes
/// `pub const NAME: u8` holding the next value, its doc comments attached, and `reserve N` skips
/// `N` values that no code holds. `NAME_COUNT:` before the list also names the count after the last value
/// (one past the highest code). A new code is a new line, never a typed number. `@plain` emits no count.
macro_rules! numbered_codes {
    (@emit $count:ident, $base:expr;) => {
        pub(crate) const $count: u8 = $base;
    };
    (@emit $count:ident, $base:expr; reserve $n:expr $(, $($rest:tt)*)?) => {
        numbered_codes!(@emit $count, $base + $n; $($($rest)*)?);
    };
    (@emit $count:ident, $base:expr; $(#[$m:meta])* $name:ident $(, $($rest:tt)*)?) => {
        $(#[$m])* pub const $name: u8 = $base;
        numbered_codes!(@emit $count, $base + 1; $($($rest)*)?);
    };
    (@plain $base:expr;) => {};
    (@plain $base:expr; reserve $n:expr $(, $($rest:tt)*)?) => {
        numbered_codes!(@plain $base + $n; $($($rest)*)?);
    };
    // The catalog's Number kinds: each carries its C twin (`c_twin::catalog_twins!` reads it).
    (@plain $base:expr; $(#[$m:meta])* $name:ident twin: $kind:ident($what:tt) $(, $($rest:tt)*)?) => {
        $(#[$m])* pub const $name: u8 = $base;
        numbered_codes!(@plain $base + 1; $($($rest)*)?);
    };
    ($count:ident: $($list:tt)*) => {
        numbered_codes!(@emit $count, 0; $($list)*);
    };
}

/// One chunk of heap rows: `$start` is the code the chunk's first row takes, `$end` the first code after
/// the chunk, `$table` the chunk's `(first code, count, uses)` entries. `$mode` is `names` (each row's `pub const`)
/// or `tables` (the chunk's entries in `$table`).
macro_rules! heap_chunk {
    ($mode:ident, $end:ident, $table:ident, $start:expr; $($body:tt)*) => {
        heap_chunk!(@go $mode, $end, $table, $start, []; $($body)*);
    };
    (@go $mode:ident, $end:ident, $table:ident, $base:expr, [$($acc:tt)*];) => {
        const $end: u8 = $base;
        heap_chunk!(@table $mode, $table, [$($acc)*]);
    };
    (@table names, $table:ident, [$($acc:tt)*]) => {};
    (@table tables, $table:ident, [$($acc:tt)*]) => {
        pub const $table: &[(u8, u8, Uses)] = &[$($acc)*];
    };
    (@go $mode:ident, $end:ident, $table:ident, $base:expr, [$($acc:tt)*]; reserve $n:expr $(, $($rest:tt)*)?) => {
        heap_chunk!(@go $mode, $end, $table, $base + $n, [$($acc)*]; $($($rest)*)?);
    };
    (@go $mode:ident, $end:ident, $table:ident, $base:expr, [$($acc:tt)*];
        $(#[$m:meta])* $name:ident : unlisted twin: $kind:ident($what:tt) $(, $($rest:tt)*)?) => {
        heap_chunk!(@name $mode, $base, $(#[$m])* $name);
        heap_chunk!(@go $mode, $end, $table, $base + 1, [$($acc)*]; $($($rest)*)?);
    };
    (@go $mode:ident, $end:ident, $table:ident, $base:expr, [$($acc:tt)*];
        $(#[$m:meta])* $name:ident : uses($dst:ident, $a:ident, $b:ident, $entry:ident) $(x $n:ident)? twin: $kind:ident($what:tt)
        $(= $pat:pat $(=> $off:expr)?)? $(, $($rest:tt)*)?) => {
        heap_chunk!(@name $mode, $base, $(#[$m])* $name);
        heap_chunk!(@go $mode, $end, $table, $base + (1 $(+ ($n) - 1)?),
            [$($acc)* ($base, 1 $(+ ($n) - 1)?, Uses { entry: Entry::$entry, dst: Slot::$dst, a: Slot::$a, b: Slot::$b }),];
            $($($rest)*)?);
    };
    (@name names, $base:expr, $(#[$m:meta])* $name:ident) => {
        $(#[$m])* pub const $name: u8 = $base;
    };
    (@name tables, $base:expr, $(#[$m:meta])* $name:ident) => {};
}

/// The whole catalog: the heap chunks in order (each chained from the one before), then the Number kinds.
/// `names` emits the heap rows' codes; `tables` emits the kinds' codes and `HEAP_TABLES`.
macro_rules! row_catalog {
    (names heap { $($chunk:tt)* } number { $($kinds:tt)* }) => {
        row_catalog!(@heap names, 0, []; $($chunk)*);
    };
    (tables heap { $($chunk:tt)* } number { $($kinds:tt)* }) => {
        row_catalog!(@heap tables, 0, []; $($chunk)*);
        numbered_codes! { @plain 0; $($kinds)* }
    };
    (@heap $mode:ident, $prev:expr, [$($tables:ident,)*];) => {
        row_catalog!(@tail $mode, $prev, [$($tables,)*]);
    };
    (@heap $mode:ident, $prev:expr, [$($tables:ident,)*]; [$end:ident $table:ident: $($body:tt)*] $($rest:tt)*) => {
        heap_chunk!($mode, $end, $table, $prev; $($body)*);
        row_catalog!(@heap $mode, $end, [$($tables,)* $table,]; $($rest)*);
    };
    (@tail names, $prev:expr, [$($tables:ident,)*]) => {
        // The last chunk's end is the heap code count: it fits the `u8` codes.
        const _: () = assert!($prev as usize <= u8::MAX as usize);
    };
    (@tail tables, $prev:expr, [$($tables:ident,)*]) => {
        const _: () = assert!($prev as usize <= u8::MAX as usize);
        pub const HEAP_TABLES: &[&[(u8, u8, Uses)]] = &[$($tables),*];
    };
}

/// The whole catalog, handed to `$consumer` with `$args` ahead of its `heap { .. } number { .. }` body.
#[macro_export] // AUDIT(TOD-2539 #65) open work order (do it, then delete this comment; never delete it unfixed): Make this one Operation catalog emit the meaning arm, heap-row table and stencil dispatch; heap_rows, numeric and key_rows consume it.
macro_rules! catalog {
    ($consumer:ident ($($args:tt)*)) => {
        $crate::heap_rows! { $consumer ($($args)*)
    number {
    MOVE twin: kernel(c_locals_rotate),
    COPY twin: kernel(c_locals_rotate),
    ADD twin: kernel(int_add),
    SUB twin: kernel(int_sub),
    MUL twin: kernel(int_mul),
    DIV twin: kernel(dbl_div),
    AND twin: kernel(bitwise),
    OR twin: kernel(bitwise),
    XOR twin: kernel(bitwise),
    SHL twin: kernel(shl_shr),
    SHR twin: kernel(shl_shr),
    USHR twin: kernel(ushr),
    LT twin: kernel(cmp_int),
    LE twin: kernel(cmp_int),
    GT twin: kernel(cmp_int),
    GE twin: kernel(cmp_int),
    EQ twin: kernel(eq_int),
    NE twin: kernel(eq_int),
    JUMP twin: kernel(empty),
    JUMP_POLL twin: kernel(empty),
    GUARD twin: none("entry tag guard; no kernel isolates it"),
    /// `GUARD` of a pinned double with its tag test left out: the destination takes the frame slot's word as a binary64
    /// (an int word widened). A proven-arguments entry runs it where the caller proved the argument a Number
    /// (`numeric::unbox_row`).
    UNBOX twin: none("proven-argument unbox; no kernel isolates it"),
    /// `GUARD` of a pinned int32 with its tag test left out: the destination takes the frame slot's low word. A
    /// proven-arguments entry runs it where the caller proved the argument an int32 (`numeric::unbox_int_row`).
    UNBOX_INT twin: none("proven-argument unbox; no kernel isolates it"),
    TAG_INIT twin: none("register tag initialization; no kernel isolates it"),
    SPILL twin: none("register spill; no kernel isolates it"),
    JUMP_WATCH twin: none("watched jump; no kernel isolates it"),
    /// Polls the interrupt flag and continues: the guard a conditional branch back passes first.
    POLL twin: kernel(empty),
    /// `POLL` that also counts the edge in the loop entry record, as `JUMP_POLL` does: the guard a loop region's
    /// conditional branch back passes first.
    POLL_COUNT twin: kernel(empty),
    /// A counted loop's preparation over its window (`counted_loop::integer_prepare`): computes count and mode,
    /// skipping the loop where no iteration runs.
    COUNTED_PREP twin: none("counted loop preparation; its loop body's rows measure it"),
    /// A counted loop's step over its window (`counted_loop::integer_advance`): back to the head while the count
    /// runs, on past the loop at its end.
    COUNTED_STEP twin: none("counted loop step; its loop body's rows measure it"),
    /// Branches to the taken successor when the first operand is truthy, or falsy (`JUMP_FALSE`).
    JUMP_TRUE twin: kernel(truthy_int),
    JUMP_FALSE twin: kernel(truthy_int),
    /// The destination takes the logical negation of the first operand's truthiness, or the Number
    /// negation of the first operand.
    NOT twin: kernel(not_op),
    NEG twin: kernel(neg_op),
    /// `%`: the staged Number remainder (`NumberOperation::Remainder`).
    REM twin: kernel(int_mod),
    /// The Math functions of one Number: the staged `NumberOperation::Math`, a double, the one definition
    /// the native runs (`staged::math::float_unary`): `sqrtsd`, `roundsd` (x86-64-v2 and up), a sign mask in
    /// a register, and `Math.round`'s composition of them, its constants immediates (`machine::constant`).
    SQRT twin: kernel(math_sqrt),
    FLOOR twin: kernel(math_floor),
    CEIL twin: kernel(math_ceil),
    TRUNC twin: kernel(math_trunc),
    ABS twin: kernel(math_abs),
    ROUND twin: kernel(math_round),
    /// `Math.fround` (the nearest binary32, as a double) and `Math.sign` of one Number, in the same staged native call.
    FROUND twin: kernel(math_fround),
    SIGN twin: kernel(math_sign),
    /// `Math.min`, `Math.max` of two Numbers (a double: `staged::math::float_extreme`) and `Math.imul` of
    /// two int32s (`staged::math::int_multiply`).
    MIN twin: kernel(math_minmax),
    MAX twin: kernel(math_minmax),
    IMUL twin: kernel(math_imul),
    /// `Math.clz32` of one Number: the leading zero bits of its ToUint32 (`staged::math::leading_zeros`), an int32.
    CLZ32 twin: kernel(math_clz32),
    /// `switch`'s case slot (`NumberOperation::IntCase`): the slot of the first operand among the labels from the
    /// second's immediate to the maximum at hole 3, an int32 into the destination. Never leaves.
    INT_CASE twin: kernel(c_switch_dense),
    /// int32 `+` and `-` the planner proved exact (a range fact of the operands): the staged int32 step
    /// with `Overflow::Impossible`, so no overflow test. Int operands only; anything else leaves through exit 0.
    ADD_NO_OVERFLOW twin: kernel(int_add_noor),
    SUB_NO_OVERFLOW twin: kernel(int_sub_noor),
    /// The jump of `if (a & b)`: branches to the taken successor unless the int32 of `a & b` is nonzero
    /// (`Comparison::Bitwise(And)`, the staged compare step's own bitwise test).
    BIT_TEST twin: kernel(c_bit_test),
    /// The jump of `a == null` or `a == undefined` (loose, `Comparison::Nullish`); `NULLISH_NE` is `a != null`.
    /// The tested operand's tag decides it; the row has no second operand.
    NULLISH_EQ twin: kernel(eq_undef_null),
    NULLISH_NE twin: kernel(eq_undef_null),
    /// Strict identity keeps the two nullish constants distinct.
    STRICT_NULL_EQ twin: kernel(eq_undef_null),
    STRICT_NULL_NE twin: kernel(eq_undef_null),
    STRICT_UNDEFINED_EQ twin: kernel(eq_undef_null),
    STRICT_UNDEFINED_NE twin: kernel(eq_undef_null),
    /// The jump of `a === true` and of `a === false` (`Comparison::Boolean`): the tested word's identity decides it.
    BOOL_TRUE twin: kernel(c_bool_flag),
    BOOL_FALSE twin: kernel(c_bool_flag),
    /// The same truth operations bound to TruthRule::NullishOrFalse.
    JUMP_TRUE_NF twin: none("no kernel tests nullish-or-false truth"),
    JUMP_FALSE_NF twin: none("no kernel tests nullish-or-false truth"),
    NOT_NF twin: none("no kernel negates nullish-or-false truth"),
    /// The integer `+`, `-` and `*` (`ArithmeticMode::Exact`, Lua's): the staged arithmetic of the same operation in
    /// the exact mode, whose int32 overflow leaves the row and whose int operands never give a binary64 result.
    EXACT_ADD twin: kernel(int_add),
    EXACT_SUB twin: kernel(int_sub),
    EXACT_MUL twin: kernel(int_mul),
    /// The floored remainder (`ArithmeticMode::Exact` `%`, Lua's): the staged remainder in the exact mode.
    FLOOR_REM twin: kernel(int_mod),
    /// Exact float division (`BINARY_OP_FLOAT_DIV`, Lua's `/`): always produces a tagged float preserving float subtype.
    EXACT_DIV twin: kernel(dbl_div),
    /// Exact negation (`UNARY_OP_EXACT_NEG`, Lua's unary `-`): preserves integer type on `-0` and overflows `i32::MIN`.
    EXACT_NEG twin: kernel(neg_op),
    /// Exact 64-bit integer bitwise ops (`BINARY_OP_INT64_*`, Lua's): reject floats instead of JS ToInt32.
    EXACT_AND twin: kernel(bitwise),
    EXACT_OR twin: kernel(bitwise),
    EXACT_XOR twin: kernel(bitwise),
    EXACT_SHL twin: kernel(shl_shr),
    EXACT_SHR twin: kernel(shl_shr),
    /// Lua exact math intrinsics (`math.sqrt`, `floor`, `ceil`, `abs`, `min`, `max`), preserving integer vs float subtypes.
    EXACT_SQRT twin: kernel(math_sqrt),
    EXACT_FLOOR twin: kernel(math_floor),
    EXACT_CEIL twin: kernel(math_ceil),
    EXACT_ABS twin: kernel(math_abs),
    EXACT_MIN twin: kernel(math_minmax),
    EXACT_MAX twin: kernel(math_minmax),
    }
        }
    };
}
