//! Check the first projection of the host's numeral row at a dynamic
//! text edge. Class and bits are separate observations so no integer
//! value is reserved for an absent result.
#![cfg(feature = "jit")]

use quench_compiled::compiled::{
    closed_code::{self, ir},
    code_heap::{CodeMemory, CodeMemoryOps1},
    object_slots,
};
use quench_emit::{Builder, FunctionBuilderContext, jit_backend};
use quench_lua::{compiler, stdlib::LuaHost};
use quench_runtime::Host;
use quench_runtime::staged::host_rows::{
    HostRow, NumberGrammar, NumberOr, NumberParser, ParsedNumber,
};
use quench_runtime::staged::value_encoding::ValueLayout;
use quench_runtime::staged::{Concrete, NumericStage};

fn parser() -> &'static NumberParser {
    let host = LuaHost::new("numeral.lua", Vec::new());
    host.global_functions()
        .into_iter()
        .find_map(|id| match host.function_row(id.0 as usize)? {
            HostRow::ParseNumber(parser) => Some(parser),
            _ => None,
        })
        .unwrap()
}

fn observe<S: NumericStage, const CLASS: bool>(
    grammar: &NumberGrammar,
    stage: &mut S,
    text: S::Word,
) -> S::Word {
    let absent = stage.constant(0);
    if CLASS {
        grammar.with_integer(stage, text, absent, |s| s.constant(1), |s, _| s.constant(2))
    } else {
        grammar.with_number(stage, text, absent, |_, bits| bits, |_, bits| bits)
    }
}

fn compile(
    row: impl FnOnce(&mut object_slots::Emit<'_, '_>, ir::Value) -> ir::Value,
) -> CodeMemory {
    compile_words(|stage, [text]| row(stage, text))
}

fn compile_words<const N: usize>(
    row: impl FnOnce(&mut object_slots::Emit<'_, '_>, [ir::Value; N]) -> ir::Value,
) -> CodeMemory {
    let isa = jit_backend::target_isa().unwrap();
    let mut signature = ir::Signature::new(isa.default_call_conv());
    let word = ir::AbiParam::new(ir::types::I64);
    signature.params.extend([word; N]);
    signature.returns.push(word);
    let mut function = ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = Builder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).try_into().unwrap();
    let result = row(&mut object_slots::emit(&mut builder), args);
    closed_code::ret(&mut builder, &[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    jit_backend::compile_function(function, isa.as_ref(), None, |code, _| {
        CodeMemory::new(code.code_buffer()).ok_or(jit_backend::NativeCompileRejection::Publish)
    })
    .unwrap()
}

fn integer_boundaries() -> impl Iterator<Item = String> {
    [1i128 << 63, -(1i128 << 63), 1i128 << 64]
        .into_iter()
        .flat_map(|base| (-32..=32).map(move |offset| base + offset))
        .flat_map(|n| {
            [
                n.to_string(),
                format!("{}{:#x}", if n < 0 { "-" } else { "" }, n.unsigned_abs()),
            ]
        })
}

fn examples() -> impl Iterator<Item = String> {
    let cases = [
        "",
        "  ",
        "abc",
        "1e-",
        "0x",
        "1.25",
        "-0.0",
        "0x1p2",
        "-0xff",
        "0",
        " +17 ",
        "0x1p-1075",
        "0x1.00000000000000001p-1075",
        "-0X0P0",
        "1.e99999999999999",
        "0x1.fffffffffffffp1023",
        "0x1.fffffffffffff8p1023",
        "1.7976931348623157e308",
        "1.00000000000000011102230246251565404236316680908203125",
        "1.00000000000000011102230246251565404236316680908203126",
        "5e-324",
    ];
    let halfway = "1.00000000000000011102230246251565404236316680908203125";
    let long = [
        format!("{halfway}{}1", "0".repeat(1200)),
        format!("0.{}1e1201", "0".repeat(1200)),
        format!("1{}e-1200", "0".repeat(1200)),
    ];
    cases
        .into_iter()
        .map(str::to_owned)
        .chain(integer_boundaries())
        .chain(long)
}

/// Obtain the composition from the interpreter's solve, so the test
/// cannot supply its own default in place of the one in the source.
fn defaulted() -> NumberOr {
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Effect, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::staged::{Constant, DecodeContext, abstract_program};

    let program = compiler::compile_chunk(b"return tonumber(arg[1]) or 37", "or.lua").unwrap();
    let constants = |i| Constant::from_pool(&program, i);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(&program)
    };
    let mut stage = Abstract::bare_host(&LuaHost::new("or.lua", Vec::new()), "_G");
    let mut entry = AbstractFrame::new(usize::from(program.function(0).registers), Slot::ANY);
    entry.slots.fill(Slot::ANY);
    let bodies = abstract_program::project(&mut stage, &program, context, (0, entry));
    bodies[0]
        .as_ref()
        .unwrap()
        .before
        .iter()
        .flatten()
        .find_map(|step| match step.effect {
            Some(Effect::NumberOr { row, .. }) => Some(row),
            _ => None,
        })
        .unwrap()
}

#[test]
fn numeric_payload_survives_specializing_the_grammar() {
    let parser = parser();
    let NumberParser::Staged(grammar) = parser else {
        panic!("Lua needs staged numerals")
    };
    let class = compile(|s, text| observe::<_, true>(grammar, s, text));
    let payload = compile(|s, text| observe::<_, false>(grammar, s, text));
    let row = defaulted();
    let composed = compile(|s, text| row.fold(s, text, |_, bits| bits, |_, n| n));
    let mut stage = Concrete::new(std::ptr::null());
    for text in examples() {
        let header = ValueLayout::string_length_word(text.len() as u64, !text.is_ascii());
        let mut record = header.to_ne_bytes().to_vec();
        record.extend_from_slice(text.as_bytes());
        let input = record.as_ptr() as u64;
        let run = |memory: &CodeMemory| {
            // SAFETY: all compiled rows have the native (u64) -> u64 ABI.
            // The live record contains its full length-prefixed byte payload.
            unsafe {
                std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64) -> u64>(memory.pointer())(
                    input,
                )
            }
        };
        let expected = reference(parser, &text);
        assert_eq!((run(&class), run(&payload)), expected, "{text:?}");
        let fallback = if expected.0 == 0 { 37 } else { expected.1 };
        assert_eq!(run(&composed), fallback, "{text:?}");
        assert_eq!(observe::<_, true>(grammar, &mut stage, input), expected.0);
        assert_eq!(observe::<_, false>(grammar, &mut stage, input), expected.1);
    }
}

fn reference(parser: &NumberParser, text: &str) -> (u64, u64) {
    match parser.parse(text) {
        None => (0, 0),
        Some(ParsedNumber::Int(n)) => (2, n as u64),
        Some(ParsedNumber::Float(value)) => {
            let expected = match text {
                "0x1p-1075" => 0.0,
                "0x1.00000000000000001p-1075" => f64::from_bits(1),
                "-0X0P0" => -0.0,
                "0x1.fffffffffffffp1023" => f64::MAX,
                "0x1.fffffffffffff8p1023" => f64::INFINITY,
                "0x1p2" => 4.0,
                _ => text.trim().parse::<f64>().unwrap(),
            };
            assert_eq!(value.to_bits(), expected.to_bits(), "{text:?}");
            (1, expected.to_bits())
        }
    }
}

#[test]
fn logical_shift_preserves_the_full_count_and_reverses_direction() {
    check_shift::<true>();
    check_shift::<false>();
}

fn check_shift<const LEFT: bool>() {
    use quench_runtime::staged::{Row, numeric::shift::Shift};

    let op = Shift::<LEFT>;
    let code = compile_words(|stage, [value, count]| op.run(stage, (value, count), &mut ()));
    // SAFETY: the emitted row has two I64 parameters and one I64 result.
    // Its executable memory remains owned by code until all calls return.
    let run = unsafe {
        std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64) -> u64>(code.pointer())
    };
    let mut stage = Concrete::new(std::ptr::null());
    let counts = (-65_i64..=65).chain([i64::MIN, i64::MAX, 1 << 32, -(1 << 32)]);
    for count in counts {
        let n = u32::try_from(count.unsigned_abs()).unwrap_or(u32::MAX);
        for value in [0, 1, u64::MAX, 1 << 63, 0x8123_4567_89ab_cdef] {
            let expected = if LEFT == (count >= 0) {
                value.checked_shl(n)
            } else {
                value.checked_shr(n)
            }.unwrap_or(0);
            let input = (value, count as u64);
            assert_eq!(op.run(&mut stage, input, &mut ()), expected);
            // SAFETY: the inputs are arbitrary integer words, as the ABI requires.
            assert_eq!(unsafe { run(input.0, input.1) }, expected);
        }
    }
}

#[test]
fn exact_float_boxing_preserves_integral_floats_and_disarms_tag_collisions() {
    use quench_runtime::staged::{Float64, NumberFact};

    fn boxed<S: NumericStage>(s: &mut S, bits: S::Word) -> S::Word {
        let word = s.f64_from_bits(bits);
        s.box_float(Float64::by_fact(word, NumberFact::float64_home()))
    }
    let code = compile(|s, bits| boxed(s, bits));
    // SAFETY: the live code takes and returns one word with the host ABI.
    let run = unsafe {
        std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64) -> u64>(code.pointer())
    };
    let mut stage = Concrete::new(std::ptr::null());
    for bits in [0, (-0.0f64).to_bits(), 1f64.to_bits(), f64::NAN.to_bits(),
                 quench_runtime::Value::TRUE.to_bits(), quench_runtime::Value::integer(17).to_bits()] {
        let expected = quench_runtime::Value::from_float_bits64(bits).to_bits();
        assert_eq!(boxed(&mut stage, bits), expected);
        // SAFETY: every bit pattern is an input to this conversion.
        assert_eq!(unsafe { run(bits) }, expected);
    }
}

struct Oracle;

impl quench_runtime::staged::abstract_program::Reduction for Oracle {
    fn evaluate(kernel: &quench_runtime::staged::abstract_program::Kernel<'_>) -> Option<u64> {
        use quench_compiled::compiled::object_slots::Emit;
        let emitted = Emit::evaluate(kernel).unwrap();
        assert_eq!(emitted, kernel.concrete().unwrap_or(0));
        Some(emitted)
    }
}

#[test]
fn scalar_specialization_preserves_edges_work_and_checked_exits() {
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Effect, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::staged::{Constant, DecodeContext, abstract_program};

    for arg in ["6", "70", "arg[1]"] {
        let source = scalar_loop(arg);
        let program = compiler::compile_chunk(source.as_bytes(), "loop.lua").unwrap();
        let constants = |i| Constant::from_pool(&program, i);
        let context = DecodeContext {
            constant_at: Some(&constants),
            ..DecodeContext::of(&program)
        };
        let mut stage = Abstract::bare_host(&LuaHost::new("loop.lua", Vec::new()), "_G");
        let mut entry = AbstractFrame::new(usize::from(program.function(0).registers), Slot::ANY);
        entry.slots.fill(Slot::ANY);
        let bodies = abstract_program::project_with::<Oracle>(&mut stage, &program, context, (0, entry));
        let mut rows = bodies[0].as_ref().unwrap().before.iter().flatten();
        if arg == "6" {
            assert!(rows.any(|r| matches!(r.effect, Some(Effect::Constant(v)) if v.as_int()==Some(15))));
        } else {
            assert!(rows.any(|r| matches!(r.effect, Some(Effect::Direct(_)))));
        }
    }
}

fn scalar_loop(arg: &str) -> String {
    format!("local function f(n)
            local i,s = 0,0
            while i < n do
                local x = (i * 2.0) / n
                if x*x > 1.0 then s = (s << 1) + 1 end
                if i == n - 4 then s = s + 3 end
                i = i + 1
            end
            return s
        end
        local v = f({arg}) return v")
}

#[test]
fn emit_specialization_accepts_only_the_entry_register_window() {
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Effect, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::staged::{Constant, DecodeContext};
    use quench_runtime::vm::specializer::Specializer;

    let program = compiler::compile_chunk(scalar_loop("6").as_bytes(), "entry.lua").unwrap();
    let constants = |i| Constant::from_pool(&program, i);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(&program)
    };
    let width = usize::from(program.lowered_function(0).registers);
    let run = |index, size| {
        let mut facts = Abstract::bare_host(&LuaHost::new("entry.lua", Vec::new()), "_G");
        let mut frame = AbstractFrame::new(size, Slot::ANY);
        frame.slots.fill(Slot::ANY);
        object_slots::Emit::rows(&mut facts, context, (index, frame)).specialize(&program)
    };
    assert!(run(u32::MAX, width).is_err());
    assert!(run(0, width + 1).is_err());
    let solved = run(0, width).unwrap();
    assert!(solved[0].as_ref().unwrap().before.iter().flatten().any(|row| {
        matches!(row.effect, Some(Effect::Constant(value)) if value.as_int() == Some(15))
    }));
}
