//! A string value's layout: a length word, then its UTF-8 bytes. The word's high bit (`STRING_NON_ASCII`) is set
//! once, where the string is made, when a unit lies past ASCII: its byte count is then no unit count, and a read by
//! unit index falls back to the engine.
use super::*;
use cranelift_codegen::ir::InstBuilder;
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_frontend::FunctionBuilder;

/// Bytes of a string value's length word, before its bytes.
pub const STRING_LENGTH_BYTES: i64 = 8;

/// The length word's flag of a string with a unit past ASCII.
pub const STRING_NON_ASCII: u64 = 1 << 63;

/// The address of the bytes of the string value at `string`: past its length word.
pub fn string_bytes(builder: &mut FunctionBuilder<'_>, string: ir::Value) -> ir::Value {
    builder.ins().iadd_imm_u(string, STRING_LENGTH_BYTES)
}

/// Whether the word `string` of a string that may be absent addresses one: `null`'s 0 and `undefined`'s word lie below
/// every string value's address.
pub fn string_present(builder: &mut FunctionBuilder<'_>, string: ir::Value) -> ir::Value {
    builder
        .ins()
        .icmp_imm_u(IntCC::UnsignedGreaterThan, string, UNDEFINED_WORD)
}

/// The length word of the string value at `string`, its flag included (a string is immutable: trusted).
pub fn string_word(builder: &mut FunctionBuilder<'_>, string: ir::Value) -> ir::Value {
    builder.ins().load(
        ir::types::I64,
        cranelift_codegen::ir::MemFlagsData::trusted(),
        string,
        0,
    )
}

/// The bytes and byte count of the string value at `string`.
pub fn string_text(builder: &mut FunctionBuilder<'_>, string: ir::Value) -> (ir::Value, ir::Value) {
    let word = string_word(builder, string);
    let count = builder.ins().band_imm_s(word, !(STRING_NON_ASCII as i64));
    (string_bytes(builder, string), count)
}

/// Whether the length word `word` is an ASCII string's, whose byte count is its unit count.
pub fn string_ascii(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> ir::Value {
    builder
        .ins()
        .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, word, 0)
}

/// Whether the int32 `index` names a unit of the ASCII string whose length word is `word`: false for a string past
/// ASCII, whose flagged word no unsigned index lies below once the flag reads as a negative bound.
pub fn ascii_unit_within(
    builder: &mut FunctionBuilder<'_>,
    word: ir::Value,
    index: ir::Value,
) -> ir::Value {
    let wide = builder.ins().sextend(ir::types::I64, index);
    let below = builder.ins().icmp(IntCC::UnsignedLessThan, wide, word);
    let ascii = string_ascii(builder, word);
    builder.ins().band(below, ascii)
}

/// The int32 unit at the int32 `index` of the ASCII string value at `string`, an index `ascii_unit_within` proved.
pub fn ascii_unit(
    builder: &mut FunctionBuilder<'_>,
    string: ir::Value,
    index: ir::Value,
) -> ir::Value {
    let wide = builder.ins().uextend(ir::types::I64, index);
    let at = builder.ins().iadd(string, wide);
    builder.ins().uload8(
        ir::types::I32,
        cranelift_codegen::ir::MemFlagsData::trusted(),
        at,
        STRING_LENGTH_BYTES as i32,
    )
}
