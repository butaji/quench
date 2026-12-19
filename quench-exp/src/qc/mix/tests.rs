//! mix on small subject programs: residual code shape and agreement with the unspecialized run.

use super::project::{self, bools, QC_INTERP as QC};
use super::*;

/// Specializes `src`'s `entry` with `division` (#t dynamic) to `svals`: the residual program text
/// and the residual entry function.
fn specialize(vm: &mut Vm, qc: Value, src: &str, entry: &str, division: &[bool], svals: &[Value]) -> (String, Value) {
    let prog = data(vm, src).unwrap();
    let entry = vm.string(entry.as_bytes());
    let division: Vec<Value> = division.iter().map(|&d| if d { Value::TRUE } else { Value::FALSE }).collect();
    let division = list(vm, &division);
    let svals = list(vm, svals);
    let prefix = vm.string(b"t");
    let residual = call(vm, "mix", &[prog, entry, division, svals, prefix]).unwrap_or_else(|e| panic!("{e}"));
    vm.registry.push(residual);
    let shown_text = text(vm, residual);
    let proto = compile_data(vm, qc, residual, "residual").unwrap_or_else(|e| panic!("{e}\n{shown_text}"));
    let f = boot::run(vm, proto).unwrap_or_else(|e| panic!("{e}\n{shown_text}"))[0];
    vm.registry.push(f);
    (shown_text, f)
}

fn run(vm: &mut Vm, f: Value, args: &[Value]) -> String {
    let r = vm.call(f, args).unwrap_or_else(|e| panic!("{}", shown(vm, e)));
    shown(vm, r.first().copied().unwrap_or(Value::NIL))
}

const POWER: &str = "(define (power x n) (if (= n 0) 1 (* x (power x (- n 1)))))";

#[test]
fn power_unfolds_to_straight_line_code() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (text, f) = specialize(&mut vm, qc, POWER, "power", &[true, false], &[Value::int(3)]);
    assert_eq!(text, "(define (t%1 %1) (* %1 (* %1 (* %1 1))))\nt%1\n");
    assert_eq!(run(&mut vm, f, &[Value::int(5)]), "125");
}

const QC_INTERP: &str = QC.source;

/// Guest programs for qc-interp, with their values.
const QC_PROGRAMS: &[(&str, &str)] = &[
    ("(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2))))) (fib 20)", "6765"),
    ("(define (sum n) (let ((i 0) (s 0)) (while (< i n) (set! s (+ s i)) (set! i (+ i 1))) s)) (sum 100)", "4950"),
    ("(define (counter) (let ((n 0)) (fn () (set! n (+ n 1)) n))) (let ((c (counter))) (c) (c) (c))", "3"),
    ("(let ((t (table))) (put! t \"x\" 4) (put! t 1 5) (* (get t \"x\") (get t 1)))", "20"),
    ("(cond ((and #t (not (= 1 2))) \"yes\") (else \"no\"))", "yes"),
    ("(define (pick x) (cond ((< x 0) 'neg) ((= x 0) 'zero) (else 'pos))) (.. (pick -1) (pick 0) (pick 3))", "negzeropos"),
    ("(or nil #f 7)", "7"),
    ("(define (loop n acc) (if (= n 0) acc (loop (- n 1) (+ acc 2)))) (loop 1000 0)", "2000"),
];

/// The first projection on qc-interp: each guest program runs alike interpreted and specialized,
/// and its specialized functions are its own, instruction for instruction (Jones optimality).
#[test]
fn first_projection_of_qc_interp_is_the_program() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, QC_INTERP, "qc-interp").unwrap();
    for &(src, want) in QC_PROGRAMS {
        let prog = data(&mut vm, src).unwrap();
        let interpreted = call(&mut vm, "qi-run", &[prog]).unwrap();
        assert_eq!(shown(&mut vm, interpreted), want, "interpreted: {src}");
        let (text, f) = specialize(&mut vm, qc, QC_INTERP, "qi-run", &[false], &[prog]);
        assert_eq!(run(&mut vm, f, &[]), want, "specialized: {src}\n{text}");
        let direct = crate::qc::boot::compile(&mut vm, qc, src.as_bytes(), "direct").unwrap();
        let rdata = data(&mut vm, &text).unwrap();
        let residual = compile_data(&mut vm, qc, rdata, "residual").unwrap();
        let guest = |p: &Proto| p.protos.iter().map(|c| instructions(c)).collect::<Vec<_>>();
        assert_eq!(guest(&residual.protos[0]), guest(&direct), "{src}\n{text}");
    }
}



fn annotate(vm: &mut Vm, src: &str, entry: &str, division: &[bool]) -> Value {
    project::annotate(vm, src, entry, division).unwrap()
}

fn generating_extension(vm: &mut Vm, ann: Value, prefix: &str) -> Value {
    project::generating_extension(vm, ann, prefix).unwrap()
}

fn generate(vm: &mut Vm, f: Value, sval: Value, prefix: &str) -> Value {
    project::generate(vm, f, sval, prefix).unwrap()
}

/// Residual program data compiled and run: the entry function it returns.
fn load_residual(vm: &mut Vm, qc: Value, residual: Value) -> Value {
    let text = text(vm, residual);
    let proto = compile_data(vm, qc, residual, "residual").unwrap_or_else(|e| panic!("{e}\n{text}"));
    let f = boot::run(vm, proto).unwrap_or_else(|e| panic!("{e}\n{text}"))[0];
    vm.registry.push(f);
    f
}

/// The second projection: mix specialized to qc-interp is a QuenchCode compiler, and what it
/// compiles is what the first projection gives.
#[test]
fn second_projection_of_qc_interp_is_a_compiler() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, QC_INTERP, "qc-interp").unwrap();
    let ann = annotate(&mut vm, QC_INTERP, "qi-run", &[false]);
    let spec = data(&mut vm, SPEC).unwrap();
    let entry = vm.string(b"specialize");
    let division = bools(&mut vm, &[false, true, true]);
    let svals = list(&mut vm, &[ann]);
    let prefix = vm.string(b"qcc");
    let compiler = call(&mut vm, "mix", &[spec, entry, division, svals, prefix]).unwrap();
    vm.registry.push(compiler);
    let ctext = text(&mut vm, compiler);
    eprintln!("compiler: {} lines, {} bytes", ctext.lines().count(), ctext.len());
    std::fs::write("/tmp/claude-0/qcc.qc", &ctext).ok();
    let compile = load_residual(&mut vm, qc, compiler);
    for &(src, want) in QC_PROGRAMS {
        let prog = data(&mut vm, src).unwrap();
        let svals = list(&mut vm, &[prog]);
        let prefix = vm.string(b"t");
        let residual = vm.call(compile, &[svals, prefix]).unwrap_or_else(|e| panic!("{}", shown(&mut vm, e)))[0];
        vm.registry.push(residual);
        let (p1, _) = specialize(&mut vm, qc, QC_INTERP, "qi-run", &[false], &[prog]);
        assert_eq!(text(&mut vm, residual), p1, "{src}");
        let f = load_residual(&mut vm, qc, residual);
        assert_eq!(run(&mut vm, f, &[]), want, "{src}");
    }
}



/// The third projection: mix specialized to itself is cogen; cogen of qc-interp is the second
/// projection's compiler, and cogen of the specializer is cogen again.
#[test]
fn third_projection_is_cogen() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, QC_INTERP, "qc-interp").unwrap();
    let ann_int = annotate(&mut vm, QC_INTERP, "qi-run", &[false]);
    let ann_spec = annotate(&mut vm, SPEC, "specialize", &[false, true, true]);
    let p2 = generating_extension(&mut vm, ann_int, "qcc");
    let cogen = generating_extension(&mut vm, ann_spec, "cogen");
    let ctext = text(&mut vm, cogen);
    eprintln!("cogen: {} definitions, {} bytes", ctext.lines().count(), ctext.len());
    std::fs::write("/tmp/claude-0/cogen.qc", &ctext).ok();
    let cogen_f = load_residual(&mut vm, qc, cogen);
    let p3 = generate(&mut vm, cogen_f, ann_int, "qcc");
    assert_eq!(text(&mut vm, p3), text(&mut vm, p2), "cogen(qc-interp) is the second projection's compiler");
    let again = generate(&mut vm, cogen_f, ann_spec, "cogen");
    assert_eq!(text(&mut vm, again), ctext, "cogen(spec) is cogen");
    for (name, r) in [("compiler", p2), ("cogen", cogen)] {
        assert!(is_block_program(&mut vm, r), "{name} is a Block program");
        assert!(!text(&mut vm, r).contains("(quote (("), "{name} quotes no nested Block: code is data, unencoded");
    }
}

fn is_block_program(vm: &mut Vm, prog: Value) -> bool {
    call(vm, "block-program?", &[prog]).unwrap().truthy()
}

/// Closure: a residual is a Block program, and mix takes it again as a subject program, giving
/// the same program back.
#[test]
fn residuals_are_blocks_mix_takes_again() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, QC_INTERP, "qc-interp").unwrap();
    for &(src, want) in QC_PROGRAMS {
        let prog = data(&mut vm, src).unwrap();
        let (text1, _) = specialize(&mut vm, qc, QC_INTERP, "qi-run", &[false], &[prog]);
        let r = data(&mut vm, &text1).unwrap();
        assert!(is_block_program(&mut vm, r), "{text1}");
        let (text2, f) = specialize(&mut vm, qc, &text1, "t%1", &[], &[]);
        assert_eq!(run(&mut vm, f, &[]), want, "{text2}");
    }
}

/// Stable facts: a constant, a method's implementation and a field's slot in a shape, set before
/// specializing.
const STABLE_FACTS: &str = "(define PI 3)
(define (dog-speak o) (.. \"woof \" o))
(define (cat-speak o) (.. \"meow \" o))
(define Animal (table)) (put! Animal \"speak\" \"dog-speak\")
(define Point (table)) (put! Point \"x\" 1) (put! Point \"y\" 2)";

/// T7, invalidation: a residual folds stable facts under a dependency; changing a fact after
/// specializing on it reverts its dependents to their generic versions, so behaviour stays exact.
#[test]
fn stable_facts_fold_and_invalidate() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, STABLE_FACTS, "facts").unwrap();
    let cases: &[(&str, &str, &str, &str, &str, &str)] = &[
        ("area", "(define (area r) (* (stable \"PI\") (* r r)))", "(* 3 (* %1 %1))", "12",
         "(stable-set! \"PI\" 4)", "16"),
        ("speak", "(define (speak o) ((global-get (stable-field \"Animal\" \"speak\")) o))", "(dog-speak %1)",
         "woof 2", "(stable-put! \"Animal\" \"speak\" \"cat-speak\")", "meow 2"),
        ("px", "(define (px p) (get p (stable-field \"Point\" \"x\")))", "(get %1 1)", "2",
         "(stable-put! \"Point\" \"x\" 2)", "3"),
    ];
    let point = data(&mut vm, "2 3").unwrap();
    vm.registry.push(point);
    for &(entry, src, folded, before, change, after) in cases {
        let (text, f) = specialize(&mut vm, qc, src, entry, &[true], &[]);
        assert!(text.contains(folded) && text.contains("depend!"), "{text}");
        let arg = if entry == "px" { point } else { Value::int(2) };
        assert_eq!(run(&mut vm, f, &[arg]), before, "{text}");
        load_source(&mut vm, change, "change").unwrap();
        let reverted = vm.get_global("t%1");
        assert_eq!(run(&mut vm, reverted, &[arg]), after, "{text}");
    }
}

/// T8, guard once: a kind test on a variable is a fact for the region it dominates, so each
/// dynamic fact is checked at most once there, and the refuted test folds away too.
#[test]
fn a_guard_is_proved_once_per_region() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let src = "(define (as-int x) (if (= (kind x) \"int\") x 0))
               (define (f x) (if (= (kind x) \"int\") (+ (as-int x) (as-int x)) (if (= (kind x) \"int\") 1 2)))";
    let (text, f) = specialize(&mut vm, qc, src, "f", &[true], &[]);
    assert_eq!(text.matches("(kind %1)").count(), 1, "{text}");
    assert_eq!(text, "(define (t%1 %1) (if (= (kind %1) \"int\") (+ %1 %1) 2))\nt%1\n");
    assert_eq!(run(&mut vm, f, &[Value::int(5)]), "10");
    let s = vm.string(b"s");
    assert_eq!(run(&mut vm, f, &[s]), "2");
}

/// The projections' entry point: cogen(qc-interp) is the second projection's compiler, memoized
/// under its provenance.
#[test]
fn entry_point_prints_the_compiler_cogen_makes() {
    let (mut vm, _) = vm_with_mix().unwrap();
    load_source(&mut vm, QC_INTERP, "qc-interp").unwrap();
    let ann = annotate(&mut vm, QC_INTERP, "qi-run", &[false]);
    let p2 = generating_extension(&mut vm, ann, "qcc");
    let g = project::compiler(&QC).unwrap();
    assert!(g.blocks.ends_with(&text(&mut vm, p2)), "the compiler after its static environment");
    assert_eq!(g.provenance.interpreter, "qc");
    let again = project::compiler(&QC).unwrap();
    assert_eq!(again.blocks, g.blocks);
}

/// QC2_PROBE: the second projection's compiler on one program, loaded by the seed and by the
/// Block compiler, against the first projection.
#[test]
fn probe_second_projection() {
    let Ok(src) = std::env::var("QC2_PROBE") else { return };
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, QC_INTERP, "qc-interp").unwrap();
    let ann = annotate(&mut vm, QC_INTERP, "qi-run", &[false]);
    let compiler = generating_extension(&mut vm, ann, "qcc");
    let by_seed = load_residual(&mut vm, qc, compiler);
    let ctext = text(&mut vm, compiler);
    let by_block = project::load_blocks(&mut vm, &ctext, "qcc").unwrap();
    for src in src.split("|||") {
        let prog = data(&mut vm, src).unwrap();
        let mut rs = Vec::new();
        for (name, f) in [("seed", by_seed), ("block", by_block)] {
            let r = generate(&mut vm, f, prog, "t");
            eprintln!("{name}: {}", text(&mut vm, r));
            rs.push(r);
        }
        let rs_first = rs[0];
        eprintln!("prog: {}", text(&mut vm, prog));
        let (p1, _) = specialize(&mut vm, qc, QC_INTERP, "qi-run", &[false], &[prog]);
        eprintln!("p1: {p1}");
        eprintln!("prog after: {}", text(&mut vm, prog));
        for r in rs {
            eprintln!("after p1: {}", text(&mut vm, r));
        }
        if std::env::var("QC2_RUN").is_ok() {
            let f = load_residual(&mut vm, qc, rs_first);
            eprintln!("ran: {}", run(&mut vm, f, &[]));
        }
    }
}
