//! mix on small subject programs: residual code shape and agreement with the unspecialized run.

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

const QC_INTERP: &str =
    concat!(include_str!("../../../qc/interp-core.qc"), include_str!("../../../qc/qc-interp.qc"));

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

fn bools(vm: &mut Vm, flags: &[bool]) -> Value {
    let v: Vec<Value> = flags.iter().map(|&d| if d { Value::TRUE } else { Value::FALSE }).collect();
    list(vm, &v)
}

/// The two-level program of `src` for `entry` and `division`, rooted.
fn annotate(vm: &mut Vm, src: &str, entry: &str, division: &[bool]) -> Value {
    let prog = data(vm, src).unwrap();
    let entry = vm.string(entry.as_bytes());
    let division = bools(vm, division);
    let ann = call(vm, "bta", &[prog, entry, division]).unwrap();
    vm.registry.push(ann);
    ann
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

/// mix specialized to the two-level program `ann` (the specializer's own division: the program
/// static, its static values and the prefix dynamic): a generating extension of `ann`.
fn generating_extension(vm: &mut Vm, ann: Value, prefix: &str) -> Value {
    let spec = data(vm, SPEC).unwrap();
    let entry = vm.string(b"specialize");
    let division = bools(vm, &[false, true, true]);
    let svals = list(vm, &[ann]);
    let prefix = vm.string(prefix.as_bytes());
    let g = call(vm, "mix", &[spec, entry, division, svals, prefix]).unwrap();
    vm.registry.push(g);
    g
}

/// Runs a generating extension (or cogen) on one static value.
fn generate(vm: &mut Vm, f: Value, sval: Value, prefix: &str) -> Value {
    let svals = list(vm, &[sval]);
    let prefix = vm.string(prefix.as_bytes());
    let r = vm.call(f, &[svals, prefix]).unwrap_or_else(|e| panic!("{}", shown(vm, e)))[0];
    vm.registry.push(r);
    r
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
        assert!(!text(&mut vm, r).contains("(quote"), "{name} quotes no Block: code is data, unencoded");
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
