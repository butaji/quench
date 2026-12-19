use super::compile_chunk;
use crate::block::Blocks;
use crate::qc::disasm::disasm;
use crate::qc::heap::ImageHeap;
use crate::qc::reader::read_all;

fn listing(src: &str) -> String {
    let (mut heap, mut b) = (ImageHeap::default(), Blocks::default());
    let forms = read_all(&mut b, src.as_bytes()).unwrap();
    let p = compile_chunk(&mut heap, &mut b, forms, "main").unwrap();
    disasm(&mut heap, &b, &p)
}

fn assert_listing(src: &str, expected: &str) {
    let got = listing(src);
    let want: String = expected.lines().map(|l| l.trim_start().trim_start_matches('|')).collect::<Vec<_>>().join("\n") + "\n";
    assert_eq!(got, want, "\n--- got ---\n{got}");
}

#[test]
fn fib_uses_fused_jumps_immediates_and_globals() {
    assert_listing(
        "(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))",
        "|fn main params=0 vararg=true regs=1 sites=1 upvals=[]
         |  0 Closure 0 0 0 0
         |  1 SetGlobal 0 0 0 0
         |  2 LoadNil 0 0 0 0
         |  3 Return1 0 0 0 0
         |  K0 = \"fib\"
         |  fn fib params=1 vararg=false regs=5 sites=2 upvals=[]
         |    0 JltI 0 2 1 1
         |    1 Return1 0 0 0 0
         |    2 GetGlobal 2 0 0 0
         |    3 AddI 3 0 65535 0
         |    4 Call 2 2 2 0
         |    5 GetGlobal 3 0 0 1
         |    6 AddI 4 0 65534 0
         |    7 Call 3 2 2 0
         |    8 Add 1 2 3 0
         |    9 Return1 1 0 0 0
         |    K0 = \"fib\"",
    );
}

#[test]
fn closures_capture_locals_as_upvalues() {
    assert_listing(
        "(let ((n 0)) (fn () (set! n (+ n 1)) n))",
        "|fn main params=0 vararg=true regs=2 sites=0 upvals=[]
         |  0 LoadI 0 0 0 0
         |  1 Closure 1 0 0 0
         |  2 Return1 1 0 0 0
         |  fn fn params=0 vararg=false regs=2 sites=0 upvals=[r0]
         |    0 GetUpval 1 0 0 0
         |    1 AddI 0 1 1 0
         |    2 SetUpval 0 0 0 0
         |    3 GetUpval 0 0 0 0
         |    4 Return1 0 0 0 0",
    );
}

#[test]
fn while_loops_jump_back_and_tail_calls() {
    assert_listing(
        "(let ((i 0) (t (list 1 \"a\" 'b))) (while (<= i 9) (put! t i (len t)) (set! i (+ i 1))) (f t))",
        "|fn main params=0 vararg=true regs=5 sites=1 upvals=[]
         |  0 LoadI 0 0 0 0
         |  1 NewTable 1 3 0 0
         |  2 LoadI 2 1 0 0
         |  3 LoadK 3 0 0 0
         |  4 LoadK 4 1 0 0
         |  5 SetList 1 3 0 0
         |  6 JleI 0 9 1 4
         |  7 Len 2 1 0 0
         |  8 SetIndex 1 0 2 0
         |  9 AddI 0 0 1 0
         |  10 Jmp 0 0 0 -5
         |  11 GetGlobal 2 2 0 0
         |  12 Move 3 1 0 0
         |  13 TailCall 2 2 0 0
         |  K0 = \"a\"
         |  K1 = \"b\"
         |  K2 = \"f\"",
    );
}

#[test]
fn the_bootstrap_compiles_the_seed() {
    let seed = include_str!("../../../qc/gen/qc-compiler.qc");
    let listing = listing(seed);
    let entry = seed.lines().last().unwrap_or_default();
    assert!(listing.contains(&format!("fn {entry} params=2")), "{listing}");
}

