//! What a closed projection's driver (`quench::aot`: the residual image, the strict replay) may emit besides
//! the staged rows (`closed::step`): its functions' structure (blocks, variables, calls, returns), the words
//! the build holds (constants, data addresses), a representation's widening to another its fact names, and
//! the dispatch over a sealed class set. The driver names entities (`ir`, `frontend`) but no instruction
//! builder: every instruction it wants is one of these or a row, so a hand-written handler does not compile.
#[allow(unused_imports)]
use crate::ext_traits::*;
use cranelift_codegen::ir::{InstBuilder, condcodes::FloatCC, condcodes::IntCC};
use cranelift_frontend::FunctionBuilder;

pub mod frontend;
pub mod ir;
mod safepoints;
pub use safepoints::{declare_roots, quiet_call};

/// The integer constant `bits` of type `ty` (an int32, a word, a byte).
pub fn constant(builder: &mut FunctionBuilder<'_>, ty: ir::Type, bits: i64) -> ir::Value {
    builder.ins().iconst(ty, bits)
}

/// The binary64 constant `number`.
pub fn number(builder: &mut FunctionBuilder<'_>, number: f64) -> ir::Value {
    builder.ins().f64const(number)
}

/// An int32 widened to the binary64 that holds it exactly (the join of an int32 fact and a Number one).
pub fn widen(builder: &mut FunctionBuilder<'_>, int32: ir::Value) -> ir::Value {
    builder.ins().fcvt_from_sint(ir::types::F64, int32)
}

/// A binary64 a fact proves an int32 (a relation held of an int32 or `undefined`, which NaN fails) as that int32.
pub fn narrow(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    builder.ins().fcvt_to_sint_sat(ir::types::I32, number)
}

/// Whether a binary64 that holds an int32 or NaN for an absent value (`undefined`, `null`) holds the int32: the
/// union's tag, read off its word.
pub fn present(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    builder.ins().fcmp(
        cranelift_codegen::ir::condcodes::FloatCC::Ordered,
        number,
        number,
    )
}

/// The word an int32-or-absent value (`undefined` or `null`) holds where it is absent: an int32 is held sign-extended
/// to a word, and this word is no sign-extended int32. Its low half is 0, so ToInt32 of the value (0 for `undefined`
/// and `null`) and its truthiness read the low half alone.
pub const ABSENT_INT32: i64 = i64::MIN;

/// The word an int32-or-absent value holds `null` as, apart from `undefined`'s (`ABSENT_INT32`): no sign-extended
/// int32 either, with a low half of 0 too, so ToInt32 and truthiness read it as `undefined`'s; a relation and
/// arithmetic read it as 0 (`optional_null_zero`).
pub const NULL_INT32: i64 = i64::MIN + (1 << 32);

/// The binary64 a Number-or-absent value holds `null` as: a quiet NaN of its own payload, so the word tells `null`
/// (which a relation and arithmetic read as 0) from `undefined` (the canonical NaN, read as NaN), and every equality
/// with a Number is false for both, as NaN's is. No Number the residual computes carries this payload: its NaNs are
/// the canonical one, and it declines the typed arrays that could build another.
pub const NULL_NUMBER: u64 = quench_runtime::staged::value_encoding::ValueLayout::CANONICAL_NAN | 1;

/// The Number a relation or arithmetic reads an int32-or-absent word as: its int32, 0 for `null` (`NULL_INT32`, whose
/// low half is 0), NaN for `undefined`.
pub fn optional_null_zero(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    let int32 = builder.ins().ireduce(ir::types::I32, word);
    let number = builder.ins().fcvt_from_sint(ir::types::F64, int32);
    let nan = builder.ins().f64const(f64::NAN);
    let undefined = builder.ins().icmp_imm_s(IntCC::Equal, word, ABSENT_INT32);
    builder.ins().select(undefined, nan, number)
}

/// The Number a relation or arithmetic reads a Number-or-absent binary64 `number` as: 0 where it holds `null`
/// (`NULL_NUMBER`), else itself (`undefined`'s NaN stays NaN).
pub fn null_as_zero(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    let null = null_number(builder, number);
    let zero = builder.ins().f64const(0.0);
    builder.ins().select(null, zero, number)
}

/// Whether an int32-or-absent word (`ABSENT_INT32`) holds an int32.
pub fn optional_present(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    // A sign-extended int32 is at least `i32::MIN`; both absent words lie below it.
    builder
        .ins()
        .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, word, i64::from(i32::MIN))
}

/// An int32-or-absent word as the Number it reads as: its int32, or NaN for `undefined` (and for `null` where an
/// operator that reads `null` as NaN never sees one, `ops::numeric`).
pub fn optional_number(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    let int32 = builder.ins().ireduce(ir::types::I32, word);
    let number = builder.ins().fcvt_from_sint(ir::types::F64, int32);
    let nan = builder.ins().f64const(f64::NAN);
    let present = optional_present(builder, word);
    builder.ins().select(present, number, nan)
}

/// A binary64 that holds an int32 or NaN for an absent value as the int32-or-absent word: `null`'s NaN
/// (`NULL_NUMBER`) as `NULL_INT32`, any other NaN as `undefined`'s `ABSENT_INT32`.
pub fn optional_of_number(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    let int32 = builder.ins().fcvt_to_sint_sat(ir::types::I32, number);
    let word = builder.ins().sextend(ir::types::I64, int32);
    let null = null_number(builder, number);
    let (null_word, undefined_word) = (
        builder.ins().iconst(ir::types::I64, NULL_INT32),
        builder.ins().iconst(ir::types::I64, ABSENT_INT32),
    );
    let absent = builder.ins().select(null, null_word, undefined_word);
    let present = present(builder, number);
    builder.ins().select(present, word, absent)
}

/// The IEEE bits of the binary64 `number`, which tell `undefined`'s NaN from `null`'s (`NULL_NUMBER`).
pub fn number_bits(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    builder.ins().bitcast(
        ir::types::I64,
        cranelift_codegen::ir::MemFlagsData::new(),
        number,
    )
}

/// Whether the Number-or-absent binary64 `number` is `null` (`NULL_NUMBER`).
pub fn null_number(builder: &mut FunctionBuilder<'_>, number: ir::Value) -> ir::Value {
    let bits = number_bits(builder, number);
    builder
        .ins()
        .icmp_imm_u(IntCC::Equal, bits, NULL_NUMBER as i64)
}

/// Whether two Number-or-absent binary64s are equal, strictly or loosely: equal numbers (NaN is no number such a value
/// holds), or, strictly, one absent value twice (its NaN's bits, `undefined`'s or `null`'s `NULL_NUMBER`), loosely,
/// any two absent values (`undefined == null`).
pub fn absent_equal(
    builder: &mut FunctionBuilder<'_>,
    [left, right]: [ir::Value; 2],
    strict: bool,
) -> ir::Value {
    let numbers = builder.ins().fcmp(FloatCC::Equal, left, right);
    let absent = if strict {
        let bits = [number_bits(builder, left), number_bits(builder, right)];
        builder.ins().icmp(IntCC::Equal, bits[0], bits[1])
    } else {
        let (left_absent, right_absent) = (
            builder.ins().fcmp(FloatCC::Unordered, left, left),
            builder.ins().fcmp(FloatCC::Unordered, right, right),
        );
        builder.ins().band(left_absent, right_absent)
    };
    builder.ins().bor(numbers, absent)
}

/// An int32-or-absent word as the binary64 Number-or-absent value that holds it: its int32, `null`'s NaN
/// (`NULL_NUMBER`) for `NULL_INT32`, `undefined`'s for `ABSENT_INT32`. A conversion of the value, which keeps `null`
/// apart, where `optional_number` is a read of it.
pub fn optional_as_number(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    let number = optional_number(builder, word);
    let null = builder.ins().icmp_imm_s(IntCC::Equal, word, NULL_INT32);
    let null_number = builder.ins().f64const(f64::from_bits(NULL_NUMBER));
    builder.ins().select(null, null_number, number)
}

/// An int32 as the 64-bit integer an edge row's ABI takes.
/// `undefined`'s word where a word holds it among objects and `null` (0): apart from `null`'s, so a strict equality
/// tells them apart, and on the first page, so a field access through it faults as through `null`.
pub const UNDEFINED_WORD: i64 = 1;

/// `word`, an object's address, `null`'s 0 or `undefined`'s `UNDEFINED_WORD`, with `undefined` read as `null`: the one
/// word a loose equality or a truthiness test reads both as. An object's address is word aligned (its low bit is 0),
/// so clearing the low bit keeps it and makes `undefined` `null`: one instruction, no compare.
pub fn absent_as_null(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    builder.ins().band_imm_s(word, !UNDEFINED_WORD)
}

/// Whether the int32 `key` lies in `0..length` (words): the one comparison a read of an element tests.
pub fn in_bounds(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> ir::Value {
    builder.ins().icmp(IntCC::UnsignedLessThan, key, length)
}

/// An int32 `key` against an array of `length` words: the index it reads at (`key` where it lies in `0..length`, else
/// 0, so the load stays in the array) and whether it lies there, the tag a read selects its element or `undefined` by.
pub fn bounded_index(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> (ir::Value, ir::Value) {
    let within = in_bounds(builder, key, length);
    let zero = builder.ins().iconst(ir::types::I32, 0);
    (builder.ins().select(within, key, zero), within)
}

/// Goes to `absent` where the pointer `word` is `null` (0) or `undefined` (`UNDEFINED_WORD`), else to `present`.
pub fn branch_on_nullish(
    builder: &mut FunctionBuilder<'_>,
    word: ir::Value,
    present: ir::Block,
    absent: ir::Block,
) {
    let nullish = builder
        .ins()
        .icmp_imm_u(IntCC::UnsignedLessThanOrEqual, word, UNDEFINED_WORD);
    builder.ins().brif(nullish, absent, &[], present, &[]);
}

/// The value of `table` at the word `index` (in its bounds), selected without a branch.
pub fn chosen(
    builder: &mut FunctionBuilder<'_>,
    index: ir::Value,
    table: &[ir::Value],
) -> ir::Value {
    let (first, rest) = table.split_first().expect("a table with a value");
    rest.iter().enumerate().fold(*first, |chosen, (at, value)| {
        let here = builder.ins().icmp_imm_s(IntCC::Equal, index, at as i64 + 1);
        builder.ins().select(here, *value, chosen)
    })
}

/// `value` where `test` is not zero, else `otherwise`.
pub fn nonzero_or(
    builder: &mut FunctionBuilder<'_>,
    test: ir::Value,
    value: ir::Value,
    otherwise: ir::Value,
) -> ir::Value {
    builder.ins().select(test, value, otherwise)
}

/// A Number `key`'s int32 truncation, and whether it converts back to the key exactly (an integer: -0 names element 0,
/// NaN none).
fn integral_truncation(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
) -> (ir::Value, ir::Value) {
    let truncated = builder.ins().fcvt_to_sint_sat(ir::types::I32, key);
    let back = builder.ins().fcvt_from_sint(ir::types::F64, truncated);
    (
        truncated,
        builder
            .ins()
            .fcmp(cranelift_codegen::ir::condcodes::FloatCC::Equal, back, key),
    )
}

/// A Number `key` against an array of `length` words, unclamped: the int32 index it reads at (valid where `present`)
/// and whether it names an element there, an integer in `0..length`.
pub fn number_test(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> (ir::Value, ir::Value) {
    let (truncated, integral) = integral_truncation(builder, key);
    let within = in_bounds(builder, truncated, length);
    (truncated, builder.ins().band(integral, within))
}

/// `number_test` with the index clamped to 0 where absent, so a fixed literal's load stays in the array.
pub fn bounded_number_index(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> (ir::Value, ir::Value) {
    let (truncated, integral) = integral_truncation(builder, key);
    let within = in_bounds(builder, truncated, length);
    let zero = builder.ins().iconst(ir::types::I32, 0);
    let index = builder.ins().select(within, truncated, zero);
    let present = builder.ins().band(integral, within);
    (builder.ins().select(present, index, zero), present)
}

/// A Number `key` that is an integer within `IntRange::EXACT` (`Val::Integer`), against an array of `length` words: the int32
/// index it reads at (`key` where it lies in `0..length`, else 0, valid where `present`) and whether it lies there. The
/// conversion is the key's exact value (no NaN, no fraction), so one unsigned compare of the 64-bit value tests the bounds.
pub fn integer_index(
    builder: &mut FunctionBuilder<'_>,
    key: ir::Value,
    length: ir::Value,
) -> (ir::Value, ir::Value) {
    let wide = integer_key(builder, key);
    let within = wide_in_bounds(builder, wide, length);
    let index = narrowed_index(builder, wide);
    let zero = builder.ins().iconst(ir::types::I32, 0);
    (builder.ins().select(within, index, zero), within)
}

/// The 64-bit key a Number that is an integer within `IntRange::EXACT` (`Val::Integer`) names: its exact value.
pub fn integer_key(builder: &mut FunctionBuilder<'_>, key: ir::Value) -> ir::Value {
    builder.ins().fcvt_to_sint_sat(ir::types::I64, key)
}

/// Whether the 64-bit key `wide` lies in `0..length` (an int32 count of words): one unsigned compare.
pub fn wide_in_bounds(
    builder: &mut FunctionBuilder<'_>,
    wide: ir::Value,
    length: ir::Value,
) -> ir::Value {
    let bound = builder.ins().uextend(ir::types::I64, length);
    builder.ins().icmp(IntCC::UnsignedLessThan, wide, bound)
}

/// The int32 index of the 64-bit key `wide`, where it lies within an array's int32 length.
pub fn narrowed_index(builder: &mut FunctionBuilder<'_>, wide: ir::Value) -> ir::Value {
    builder.ins().ireduce(ir::types::I32, wide)
}

/// Goes to `below` where the int32 `index` is less than the int32 `bound` (signed), else to `past`.
pub fn branch_below(
    builder: &mut FunctionBuilder<'_>,
    index: ir::Value,
    bound: ir::Value,
    below: ir::Block,
    past: ir::Block,
) {
    let is_below = builder.ins().icmp(IntCC::SignedLessThan, index, bound);
    builder.ins().brif(is_below, below, &[], past, &[]);
}

/// The int32 `value` plus one.
pub fn incremented(builder: &mut FunctionBuilder<'_>, value: ir::Value) -> ir::Value {
    builder.ins().iadd_imm_s(value, 1)
}

pub fn sign_extended(builder: &mut FunctionBuilder<'_>, int32: ir::Value) -> ir::Value {
    builder.ins().sextend(ir::types::I64, int32)
}

/// The int64 `value` plus `by`.
pub fn offset(builder: &mut FunctionBuilder<'_>, value: ir::Value, by: i64) -> ir::Value {
    builder.ins().iadd_imm_s(value, by)
}

/// The int64 `first` less `second`.
pub fn difference(
    builder: &mut FunctionBuilder<'_>,
    first: ir::Value,
    second: ir::Value,
) -> ir::Value {
    builder.ins().isub(first, second)
}

/// The int64 `value` times `by`.
pub fn scaled(builder: &mut FunctionBuilder<'_>, value: ir::Value, by: i64) -> ir::Value {
    builder.ins().imul_imm_s(value, by)
}

/// The int64 `first` plus `second`.
pub fn sum(builder: &mut FunctionBuilder<'_>, first: ir::Value, second: ir::Value) -> ir::Value {
    builder.ins().iadd(first, second)
}

/// The int32 low word of the int64 `wide`, which holds an int32 by its fact.
pub fn truncated(builder: &mut FunctionBuilder<'_>, wide: ir::Value) -> ir::Value {
    builder.ins().ireduce(ir::types::I32, wide)
}

/// The int64 tests `first` and `second` both hold (each is 0 or 1).
pub fn conjoin(
    builder: &mut FunctionBuilder<'_>,
    first: ir::Value,
    second: ir::Value,
) -> ir::Value {
    builder.ins().band(first, second)
}

/// Whether every key `base + low` and `base + reach + high` lies in `0..length` (int64 words, signed): the entry
/// guard of an access whose key advances by `reach` over the loop's iterations (`reach` 0 where it does not).
pub fn keys_within(
    builder: &mut FunctionBuilder<'_>,
    base: ir::Value,
    reach: ir::Value,
    (low, high): (i64, i64),
    length: ir::Value,
) -> ir::Value {
    let first = builder.ins().iadd_imm_s(base, low);
    let far = builder.ins().iadd(base, reach);
    let far = builder.ins().iadd_imm_s(far, high);
    let from_start = builder
        .ins()
        .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, first, 0);
    let before_end = builder.ins().icmp(IntCC::SignedLessThan, far, length);
    builder.ins().band(from_start, before_end)
}

/// Goes to `block` with `arguments`.
pub fn jump(builder: &mut FunctionBuilder<'_>, block: ir::Block, arguments: &[ir::Value]) {
    let arguments: Vec<ir::BlockArg> = arguments.iter().copied().map(ir::BlockArg::Value).collect();
    builder.ins().jump(block, &arguments);
}

/// Goes to `then` where `test` is not zero, else to `otherwise`.
pub fn branch(
    builder: &mut FunctionBuilder<'_>,
    test: ir::Value,
    then: ir::Block,
    otherwise: ir::Block,
) {
    builder.ins().brif(test, then, &[], otherwise, &[]);
}

/// Returns `values` from the function.
pub fn ret(builder: &mut FunctionBuilder<'_>, values: &[ir::Value]) {
    builder.ins().return_(values);
}

/// Calls `callee` with `arguments`: its results.
pub fn call(
    builder: &mut FunctionBuilder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
) -> Vec<ir::Value> {
    let call = call_site(builder, callee, arguments);
    builder.inst_results(call).to_vec()
}

/// The call instruction of `callee` with `arguments`.
fn call_site(
    builder: &mut FunctionBuilder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
) -> cranelift_codegen::ir::Inst {
    builder.ins().call(callee, arguments)
}

/// Calls `callee` where a handler protects the call (`try_call`): the call site names `landing` in the image's
/// site table, so a throw past it resumes there with the error in its one parameter (a `pointer`), and a return goes
/// on with the call's results. Leaves the builder in `landing`; the results are those of the block the caller
/// switches to after the handler's code, the second value returned.
pub fn protected_call(
    builder: &mut FunctionBuilder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
    pointer: ir::Type,
) -> (ir::Block, ir::Block) {
    use cranelift_codegen::ir::{BlockCall, ExceptionTableData, ExceptionTableItem};
    let signature = builder.func.dfg.ext_funcs[callee].signature;
    let returns: Vec<ir::Type> = builder.func.dfg.signatures[signature]
        .returns
        .iter()
        .map(|param| param.value_type)
        .collect();
    let normal = builder.create_block();
    for ty in &returns {
        builder.append_block_param(normal, *ty);
    }
    let landing = builder.create_block();
    builder.append_block_param(landing, pointer);
    let pool = &mut builder.func.dfg.value_lists;
    let returned = BlockCall::new(
        normal,
        (0..returns.len()).map(|at| ir::BlockArg::TryCallRet(at as u32)),
        pool,
    );
    let caught = BlockCall::new(landing, [ir::BlockArg::TryCallExn(0)], pool);
    let table = builder
        .func
        .dfg
        .exception_tables
        .push(ExceptionTableData::new(
            signature,
            returned,
            [ExceptionTableItem::Default(caught)],
        ));
    builder.ins().try_call(callee, arguments, table);
    builder.switch_to_block(landing);
    (landing, normal)
}

/// Ends a block after a call that never returns (the throw edge): no run reaches the trap.
pub fn unreachable(builder: &mut FunctionBuilder<'_>) {
    let code = cranelift_codegen::ir::TrapCode::user(1)
        .unwrap_or(cranelift_codegen::ir::TrapCode::STACK_OVERFLOW);
    builder.ins().trap(code);
}

/// The address of the frame slot `slot`.
pub fn slot_address(
    builder: &mut FunctionBuilder<'_>,
    pointer: ir::Type,
    slot: ir::StackSlot,
) -> ir::Value {
    builder.ins().stack_addr(pointer, slot, 0)
}

/// The word an edge row wrote at `address`, a frame slot's (an out parameter, trusted: the frame owns it).
pub fn slot_word(
    builder: &mut FunctionBuilder<'_>,
    pointer: ir::Type,
    address: ir::Value,
) -> ir::Value {
    builder.ins().load(
        pointer,
        cranelift_codegen::ir::MemFlagsData::trusted(),
        address,
        0,
    )
}

/// Bytes of a string value's length word, before its bytes.
pub const STRING_LENGTH_BYTES: i64 = 8;

/// The address of the bytes of the string value at `string`: past its length word.
pub fn string_bytes(builder: &mut FunctionBuilder<'_>, string: ir::Value) -> ir::Value {
    builder.ins().iadd_imm_u(string, STRING_LENGTH_BYTES)
}

/// The address of the data symbol `symbol`.
pub fn data_address(
    builder: &mut FunctionBuilder<'_>,
    pointer: ir::Type,
    symbol: ir::GlobalValue,
) -> ir::Value {
    builder.ins().symbol_value(pointer, symbol)
}

/// A count a word holds that its fact proves below 2^31 (a line's length), as its int32.
pub fn count(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    builder.ins().ireduce(ir::types::I32, word)
}

/// Whether `word` is 0, as a boolean byte (an iterator result's `done`, its line's address null past the last).
pub fn is_null(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    builder.ins().icmp_imm_u(IntCC::Equal, word, 0)
}

/// Dispatches on the class word `word` of a sealed class set: to each case's block where the word is its
/// class, else to `last` (the set is exact, so the last class needs no test).
pub fn dispatch(
    builder: &mut FunctionBuilder<'_>,
    word: ir::Value,
    cases: &[(u32, ir::Block)],
    last: ir::Block,
) {
    for (class, arm) in cases {
        let next = builder.create_block();
        let is = builder
            .ins()
            .icmp_imm_s(IntCC::Equal, word, i64::from(*class));
        builder.ins().brif(is, *arm, &[], next, &[]);
        builder.switch_to_block(next);
    }
    builder.ins().jump(last, &[]);
}

/// Calls the function a class set's dispatch table `table` (one address per class from `lowest` on) holds for the
/// class word `word` (the set is exact, so the word indexes an entry): one load and one indirect call, a safepoint
/// where `collects`.
pub fn table_call(
    builder: &mut FunctionBuilder<'_>,
    (table, lowest): (ir::Value, i64),
    word: ir::Value,
    (signature, collects): (cranelift_codegen::ir::SigRef, bool),
    arguments: &[ir::Value],
) -> Vec<ir::Value> {
    let pointer = builder.func.dfg.value_type(table);
    let bytes = i64::from(pointer.bytes());
    // The lowest class's bias is the load's displacement, so the address is one `table + word * 8 - bias` operand.
    let offset = builder.ins().imul_imm_s(word, bytes);
    let entry = builder.ins().iadd(table, offset);
    let flags = cranelift_codegen::ir::MemFlagsData::trusted()
        .with_readonly()
        .with_can_move();
    let bias = i32::try_from(lowest * bytes).unwrap_or(i32::MAX);
    let callee = builder.ins().load(pointer, flags, entry, -bias);
    let call = builder.ins().call_indirect(signature, callee, arguments);
    if !collects {
        builder.declare_call_cannot_collect(call);
    }
    builder.inst_results(call).to_vec()
}

/// The word of a closure set's member (`tag` in 1..8): the record address `word` (8-aligned, 0 for a closure with no
/// record) with the member's tag in its low bits.
pub fn tagged(builder: &mut FunctionBuilder<'_>, word: ir::Value, tag: i64) -> ir::Value {
    builder.ins().bor_imm_s(word, tag)
}

/// A closure set's word as its member's tag and its record's address.
pub fn untagged(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> (ir::Value, ir::Value) {
    let tag = builder.ins().band_imm_s(word, CLOSURE_TAG_MASK);
    let record = builder.ins().band_imm_s(word, !CLOSURE_TAG_MASK);
    (tag, record)
}

/// The low bits of a closure set's word that hold its member's tag: a record is word-aligned, so they are free.
pub const CLOSURE_TAG_MASK: i64 = 7;

/// Goes on to `holds` where the edge's answer `asked` (0 or not) is `answer`, else to `differs`.
pub fn branch_on_answer(
    builder: &mut FunctionBuilder<'_>,
    asked: ir::Value,
    answer: bool,
    holds: ir::Block,
    differs: ir::Block,
) {
    let code = if answer {
        IntCC::Equal
    } else {
        IntCC::NotEqual
    };
    let wrong = builder.ins().icmp_imm_s(code, asked, 0);
    builder.ins().brif(wrong, differs, &[], holds, &[]);
}
