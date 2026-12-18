//! Bytecode tests: encoded records.

use super::*;

/// The `source` text of `compact_encoding_names_every_atom_by_its_text`.
const COMPACT_ENCODING_NAMES_EVERY_ATOM_BY_ITS_TEXT_SOURCE: &str = r#"
        var shared = 1; let lexical = 2;
        function outer(first, { nested: { inner } }, ...rest) {
            const object = { alpha: first, beta: [1, 2, 3], gamma() { return this.alpha; } };
            object.alpha.toString();
            object.delta = object.beta.length + inner;
            with (object) { alpha; }
            eval("first + lexical");
            return `${object.gamma()}-${rest.join(",")}`;
        }
        class Shape { field = 1; static count = 0; get area() { return this.field; } method() { return Shape.count; } }
        const arrow = (value) => value?.property ?? /pattern/g.source;
        function* sequence() { yield shared; }
    "#;

/// The shift that places each atom past the names the reader already holds.
const ATOM_SHIFT: u32 = 1 << 12;
/// The shift of a widened fixture: atom ids past a narrow immediate.
const WIDE_ATOM_SHIFT: u32 = 1 << 17;

/// The compact encoding of the source, with the atom order it names atoms by and each
/// original atom id by text.
struct CompactFixture {
    program: ResidualProgram,
    bytes: Vec<u8>,
    order: Vec<u32>,
    original: std::collections::HashMap<std::rc::Rc<str>, u32>,
}

fn compact_fixture() -> CompactFixture {
    let program = crate::Engine::specialize(
        COMPACT_ENCODING_NAMES_EVERY_ATOM_BY_ITS_TEXT_SOURCE,
        "compact-atoms.js",
    )
    .unwrap();
    // Encoding builds a released record only for the time it writes it; the comparisons
    // below read the original's records.
    program.compile_released();
    let (bytes, order) = program.encode_compact();
    let original: std::collections::HashMap<std::rc::Rc<str>, u32> = order
        .iter()
        .map(|&atom| (std::rc::Rc::from(&program.atoms[atom as usize]), atom))
        .collect();
    assert_eq!(
        original.len(),
        order.len(),
        "the test source names each atom once"
    );
    CompactFixture {
        program,
        bytes,
        order,
        original,
    }
}

/// The fixture's encoding decoded with every original atom id shifted by `shift`.
fn decode_shifted(
    bytes: &[u8],
    original: &std::collections::HashMap<std::rc::Rc<str>, u32>,
    shift: u32,
) -> Result<ResidualProgram, String> {
    let text = super::super::SourceText::Shared(std::sync::Arc::from(
        COMPACT_ENCODING_NAMES_EVERY_ATOM_BY_ITS_TEXT_SOURCE,
    ));
    ResidualProgram::decode_compact(
        std::rc::Rc::new(bytes.to_vec()),
        &mut |name| original[name] + shift,
        text,
    )
}

/// The fixture's atoms at their ids shifted by `shift`, each named by its text.
fn shifted_atom_table(fixture: &CompactFixture, shift: u32) -> super::super::AtomTable {
    let mut table =
        vec![std::rc::Rc::<str>::from(""); (shift as usize) + fixture.program.atoms.len()];
    for &atom in &fixture.order {
        table[(atom + shift) as usize] = std::rc::Rc::from(&fixture.program.atoms[atom as usize]);
    }
    super::super::AtomTable::from_rcs(&table)
}

/// Each instruction of `program`'s functions, with the atom its immediate names (shifted
/// back by `shift`) where it names one.
fn named_instructions(program: &ResidualProgram, shift: u32) -> Vec<(Op, Option<u32>)> {
    program
        .functions
        .iter()
        .flat_map(|function| {
            function.code.iter().map(move |instruction| {
                let instruction =
                    super::super::control_flow::instruction_at(function, *instruction).unwrap();
                (
                    instruction.op(),
                    instruction
                        .op()
                        .immediate_names_atom(instruction.b())
                        .then(|| instruction.imm() - shift),
                )
            })
        })
        .collect()
}

/// A compact encoding names every atom by its text: decoded under ids its reader's VM gives,
/// here each original id shifted past names the reader already holds, the program encodes
/// to the same bytes. The shift keeps the atoms' order, so atom-sorted bindings keep theirs,
/// and a field the encoding misses would be written with its shifted id instead.
#[test]
fn compact_encoding_names_every_atom_by_its_text() {
    let fixture = compact_fixture();
    let mut decoded = decode_shifted(&fixture.bytes, &fixture.original, ATOM_SHIFT).unwrap();
    decoded.atoms = shifted_atom_table(&fixture, ATOM_SHIFT);
    // Every record but the root's stays encoded until its first read; validation reads all.
    assert!(decoded.functions[0].record().is_some());
    assert!(
        decoded.functions[1..]
            .iter()
            .all(|slot| slot.record().is_none())
    );
    decoded.validate().unwrap();
    assert_eq!(decoded.encode_compact().0, fixture.bytes);
    let shifted = |program: &ResidualProgram| {
        program
            .functions
            .iter()
            .filter_map(|function| function.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        shifted(&decoded),
        shifted(&fixture.program)
            .iter()
            .map(|atom| atom + ATOM_SHIFT)
            .collect::<Vec<_>>()
    );
}

/// Ids past a narrow immediate widen the instructions naming them, as compiling does.
#[test]
fn compact_encoding_widens_atom_ids_past_narrow_immediates() {
    let fixture = compact_fixture();
    let mut narrow = decode_shifted(&fixture.bytes, &fixture.original, ATOM_SHIFT).unwrap();
    narrow.atoms = shifted_atom_table(&fixture, ATOM_SHIFT);
    narrow.validate().unwrap();
    let widened = decode_shifted(&fixture.bytes, &fixture.original, WIDE_ATOM_SHIFT).unwrap();
    widened.compile_released();
    let wide_count = |program: &ResidualProgram| -> usize {
        program
            .functions
            .iter()
            .map(|function| function.wide.len())
            .sum()
    };
    assert!(
        wide_count(&widened) > wide_count(&narrow),
        "atom ids past a narrow immediate are widened"
    );
    assert_eq!(
        named_instructions(&narrow, ATOM_SHIFT),
        named_instructions(&widened, WIDE_ATOM_SHIFT)
    );
}

/// The load checks the body; each deferred record is checked as it decodes.
#[test]
fn compact_encoding_checks_the_body_at_load() {
    let fixture = compact_fixture();
    let encoding = &fixture.bytes[..fixture.bytes.len() - size_of::<u64>()];
    let region = super::super::binary::region_start(encoding).unwrap();
    let mut corrupted = fixture.bytes.clone();
    corrupted[region / 2] ^= 1;
    assert!(decode_shifted(&corrupted, &fixture.original, 0).is_err());
}

#[test]
fn compact_encoding_checks_each_deferred_record_as_it_decodes() {
    let fixture = compact_fixture();
    let encoding = &fixture.bytes[..fixture.bytes.len() - size_of::<u64>()];
    let region = super::super::binary::region_start(encoding).unwrap();
    let mut corrupted = fixture.bytes.clone();
    corrupted[region] ^= 1;
    let lazy = decode_shifted(&corrupted, &fixture.original, ATOM_SHIFT)
        .expect("a deferred record is not read at load");
    let records = lazy.encoded_records.as_deref().unwrap();
    let first_deferred = (0..lazy.functions.len())
        .find(|&index| records.ranges[index].is_some_and(|record| record.start as usize == region))
        .unwrap();
    assert!(
        super::super::binary::decode_deferred_function(records, first_deferred)
            .unwrap()
            .is_err()
    );
}

/// The `Call` instructions of `function` whose results are dead, by pc.
fn dead_call_sites(program: &ResidualProgram, function: &Function, index: usize) -> Vec<u32> {
    let Some(masks) = program.register_root_masks(index as u32) else {
        return Vec::new();
    };
    function
        .instructions()
        .enumerate()
        .filter(|(pc, instruction)| {
            instruction.op() == Op::Call
                && crate::compile::liveness::call_result_dead(*instruction, *pc, masks)
        })
        .map(|(pc, _)| pc as u32)
        .collect()
}

#[test]
fn derived_function_facts_round_trip_and_match_their_derivation() {
    let source = "function g() { return 1; }\nfunction f(x) { g(); const kept = g(); x(); return kept + x(); }\nf(() => 2);";
    let program = crate::Engine::specialize(source, "dead-call-results.js").unwrap();
    let mut claimed = 0;
    for index in 0..program.function_count() {
        claimed += dead_call_sites(&program, program.function(index), index).len();
    }
    assert!(claimed > 0, "the unused `g()` and `x()` results are dead");
    let decoded = residual_round_trip(&program, "dead-call-results").unwrap();
    for index in 0..program.function_count() {
        let (original, decoded_function) = (program.function(index), decoded.function(index));
        assert_eq!(
            dead_call_sites(&program, original, index),
            dead_call_sites(&decoded, decoded_function, index)
        );
        assert_eq!(
            program.entry_fill(original),
            decoded.entry_fill(decoded_function)
        );
        // The decoder seeds the facts the encoder derived (`Function::derived_facts`).
        assert_eq!(
            original.derived_facts(&program, original.names_resolve_statically(&program)),
            decoded_function.derived_facts(
                &decoded,
                decoded_function.names_resolve_statically(&decoded)
            )
        );
    }
    assert_eq!(decoded.validate(), Ok(()));
}

#[test]
fn encoding_builds_released_records_as_compiling_them_all_would() {
    // Encoding builds each released record only while it writes it; the bytes are those of
    // a program whose released records were all compiled again first.
    let sources = [
        "function outer(a){ const f = x => x + a; class K { m(){ return f(1); } static s(){ return 2; } get g(){ return 3; } } return new K().m() + K.s(); }\nouter(1);",
        "var ns; (function(ns){ function a(){ return b(); } function b(){ return 1; } ns.a = a; ns.c = { d(){ return a(); }, e: () => ns.a() }; })(ns || (ns = {}));\nns.c.d();",
        "function* gen(){ yield 1; } async function f(){ await 0; return [...gen()].map(v => v * 2); }\nf();",
    ];
    for (index, source) in sources.into_iter().enumerate() {
        let name = format!("released-encoding-{index}.js");
        let streamed = crate::Engine::specialize(source, &name).unwrap();
        let eager = crate::Engine::specialize(source, &name).unwrap();
        assert!(
            streamed
                .functions
                .iter()
                .any(|slot| slot.record().is_none()),
            "the program releases replayable records"
        );
        eager.compile_released();
        assert_eq!(streamed.encode_compact().0, eager.encode_compact().0);
        assert!(
            streamed
                .functions
                .iter()
                .any(|slot| slot.record().is_none()),
            "encoding keeps them released"
        );
    }
}

/// A load that encodes each record it releases (`ReleasedRecords::Encoded`) gives the encoding
/// of the program whose released records compile again to be written: decoded, the same
/// headers and records, whose facts hold. Only the order of its compact atom ids differs.
#[test]
fn load_encoded_records_decode_as_records_compiled_again() {
    let sources = load_encoded_record_sources();
    for (index, source) in sources.into_iter().enumerate() {
        let name = format!("load-encoding-{index}.js");
        let compile = |released| {
            crate::Engine::specialize_script_with_atom_prefix(
                source,
                &name,
                &crate::compile::StaticAtomPrefix,
                released,
            )
            .unwrap()
        };
        let encoded = compile(crate::compile::ReleasedRecords::Encoded);
        let dropped = compile(crate::compile::ReleasedRecords::Dropped);
        assert!(
            encoded.functions.iter().any(|slot| slot.record().is_none()),
            "the program releases records during its load"
        );
        let decode = |program: &ResidualProgram| decode_compact_copy(program, source);
        let ((from_load, load_atoms), (compiled_again, atoms)) =
            (decode(&encoded), decode(&dropped));
        assert_eq!(load_atoms, atoms, "{name}");
        assert_functions_match(&from_load, &compiled_again, &name);
        // The encoding took the load's records; another compiles them again, as a clone does.
        assert_eq!(decode(&encoded).1, atoms);
    }
}

/// Every function of `from_load` has the header and record `compiled_again` compiled.
fn assert_functions_match(
    from_load: &ResidualProgram,
    compiled_again: &ResidualProgram,
    name: &str,
) {
    assert_eq!(from_load.functions.len(), compiled_again.functions.len());
    for function in 0..from_load.functions.len() {
        assert_eq!(
            format!("{:?}", from_load.functions[function].header()),
            format!("{:?}", compiled_again.functions[function].header()),
            "{name}: function {function}'s header"
        );
        assert_eq!(
            format!("{:?}", from_load.function(function)),
            format!("{:?}", compiled_again.function(function)),
            "{name}: function {function}'s record"
        );
    }
}

fn decode_compact_copy(program: &ResidualProgram, source: &str) -> (ResidualProgram, Vec<u32>) {
    let (bytes, order) = program.encode_compact();
    let ids: std::collections::HashMap<&str, u32> = order
        .iter()
        .rev()
        .map(|&atom| (&program.atoms[atom as usize], atom))
        .collect();
    let text = super::super::SourceText::Shared(std::sync::Arc::from(source));
    let mut decoded =
        ResidualProgram::decode_compact(std::rc::Rc::new(bytes), &mut |name| ids[name], text)
            .unwrap();
    decoded.atoms = program.atoms.clone();
    decoded.validate().unwrap();
    let mut atoms = order;
    atoms.sort_unstable();
    atoms.dedup();
    (decoded, atoms)
}

fn load_encoded_record_sources() -> impl IntoIterator<Item = &'static str> {
    [
        "function outer(a){ const f = x => x + a; class K { m(){ return f(1); } static s(){ return 2; } get g(){ return 3; } } return new K().m() + K.s(); }\nouter(1);",
        "var ns; (function(ns){ function a(){ return b(); } function b(){ return 1; } ns.a = a; ns.c = { d(){ return a(); }, e: () => ns.a() }; })(ns || (ns = {}));\nns.c.d();",
        "function* gen(){ yield 1; } async function f(){ await 0; return [...gen()].map(v => v * 2); }\nf();",
        // Released before the code around them names them.
        "var named = function () { return 1; }; let arrow = () => named(); const o = { k: function () { return arrow; } };\nexports = [named, arrow, o];",
        // The functions around a released one decide whether its names resolve statically.
        "function host(){ function inner(){ return typeof missing; } with ({}) { inner(); } return inner; }\nfunction direct(){ function inner(){ return 1; } return eval('inner()'); }\nfunction plain(){ function inner(){ return free; } return inner; }",
        "function sum(a, b) { let total = 0; for (let i = 0; i < a; i++) { total += i * b; } return total; }\nfunction user(){ return sum(1, 2) + Math.max(1, 2); }",
    ]
}

#[test]
fn unbounded_deferred_function_is_rejected() {
    let source = "function f() { return 1; } f();";
    let mut program = crate::Engine::specialize(source, "unbounded.js").unwrap();
    program.compile_released();
    let mut unbounded = (*program.functions[1].record().unwrap()).clone();
    unbounded.code = vec![Instr::new(Op::Nop, 0, 0, 0, 0)];
    program.functions[1] = FunctionSlot::compiled(unbounded);
    let (bytes, _) = program.encode_compact();
    let decoded = ResidualProgram::decode_compact(
        std::rc::Rc::new(bytes),
        &mut |name| program.atoms.iter().position(|s| s == name).unwrap() as u32,
        super::super::SourceText::Shared(std::sync::Arc::from(source)),
    )
    .unwrap();
    let err = binary::decode_deferred_function(decoded.encoded_records.as_ref().unwrap(), 1)
        .expect("function 1 is deferred")
        .expect_err("unbounded deferred bytecode must fail");
    assert!(err.contains("unbounded"));
}
