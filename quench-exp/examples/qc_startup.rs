//! Startup cost of native QuenchCode, for callgrind: `empty` (a VM), `install` (plus native qc.qc),
//! `small` (plus compiling one definition), anything else (plus compiling qc.qc).

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut vm = ql::vm::Vm::new();
    if mode == "empty" { return; }
    ql::qc::primitives::register(&mut vm);
    let qc = ql::qc::boot::compiler(&mut vm).unwrap();
    if mode == "install" { return; }
    let src: &[u8] = if mode == "small" { b"(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))" } else { include_bytes!("../src/qc/qc.qc") };
    let p = ql::qc::boot::compile(&mut vm, qc, src, "x").unwrap();
    std::hint::black_box(p);
}
