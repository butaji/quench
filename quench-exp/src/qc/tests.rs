//! QuenchCode end to end on the VM: programs compiled by the bootstrap and by native qc.qc run
//! alike; qc.qc, as bytecode compiled by itself and natively, reproduces the bootstrap's image.

use crate::proto::Proto;
use crate::qc::boot::{compile, compiler, run};
use crate::qc::compile::compile_chunk;
use crate::qc::image;
use crate::qc::primitives::register;
use crate::qc::reader::read_all;
use crate::value::Value;
use crate::vm::Vm;

const QC_SOURCE: &[u8] = include_bytes!("qc.qc");

const PROGRAMS: &[(&str, &str)] = &[
    ("(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2))))) (fib 20)", "6765"),
    ("(define (counter) (let ((n 0)) (fn () (set! n (+ n 1)) n))) (let ((c (counter))) (c) (c) (c))", "3"),
    ("(let ((i 0) (s 0)) (while (< i 100) (set! s (+ s i)) (set! i (+ i 1))) s)", "4950"),
    ("(get '(a (b c) 3) 2)", "table"),
    ("(let ((d '(a (b c) 3))) (.. (get d 1) (get (get d 2) 2) (get d 3)))", "ac3"),
    ("(let ((t (table))) (put! t \"x\" 4) (put! t 1 5) (* (get t \"x\") (get t 1)))", "20"),
    ("(cond ((and #t (not (= 1 2))) \"yes\") (else \"no\"))", "yes"),
    ("(let ((fs (list))) (let ((i 0)) (while (< i 3) (let ((j i)) (put! fs (+ j 1) (fn () j))) (set! i (+ i 1)))) (+ ((get fs 1)) ((get fs 3))))", "2"),
    ("(or nil #f 7)", "7"),
    ("(define (loop n acc) (if (= n 0) acc (loop (- n 1) (+ acc 2)))) (loop 100000 0)", "200000"),
];

fn vm() -> Vm {
    let mut vm = Vm::new();
    register(&mut vm);
    vm
}

/// The first result of running `p`, printed (tables as "table").
fn result(vm: &mut Vm, p: Proto) -> String {
    let v = run(vm, p).unwrap().first().copied().unwrap_or(Value::NIL);
    if crate::qc::vm_heap::kind(v) == "table" { "table".into() } else { String::from_utf8_lossy(&vm.print_value(v)).into_owned() }
}

#[test]
fn programs_run_the_same_from_the_bootstrap_and_native_qc() {
    let mut vm = vm();
    let qc = compiler(&mut vm).unwrap();
    for &(src, want) in PROGRAMS {
        let boot = compile_chunk(&mut vm, &read_all(src.as_bytes()).unwrap(), "main").unwrap();
        assert_eq!(result(&mut vm, boot), want, "bootstrap: {src}");
        let hosted = compile(&mut vm, qc, src.as_bytes(), "main").unwrap();
        assert_eq!(result(&mut vm, hosted), want, "native qc.qc: {src}");
    }
}

#[test]
fn qc_compiles_itself_to_a_fixpoint_equal_to_the_bootstrap() {
    let mut vm = vm();
    let boot = compile_chunk(&mut vm, &read_all(QC_SOURCE).unwrap(), "qc").unwrap();
    let stage0 = image::write(&mut vm, &boot);
    let stage1 = run(&mut vm, boot).unwrap()[0];
    vm.registry.push(stage1);
    let p1 = compile(&mut vm, stage1, QC_SOURCE, "qc").unwrap();
    let image1 = image::write(&mut vm, &p1);
    let stage2 = run(&mut vm, p1).unwrap()[0];
    vm.registry.push(stage2);
    let p2 = compile(&mut vm, stage2, QC_SOURCE, "qc").unwrap();
    assert_eq!(image::write(&mut vm, &p2), image1, "qc.qc compiled by itself is a fixpoint");
    assert_eq!(image1, stage0, "and equals the bootstrap's compilation");
}


#[test]
fn native_qc_compiles_qc_to_the_bootstrap_image() {
    let mut vm = vm();
    let boot = compile_chunk(&mut vm, &read_all(QC_SOURCE).unwrap(), "qc").unwrap();
    let qc = compiler(&mut vm).unwrap();
    let p = compile(&mut vm, qc, QC_SOURCE, "qc").unwrap();
    assert_eq!(image::write(&mut vm, &p), image::write(&mut vm, &boot));
}
