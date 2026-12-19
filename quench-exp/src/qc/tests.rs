//! QuenchCode end to end on the VM: programs compiled by the bootstrap and by the generated
//! compiler (the native seed) run alike, with one function tree.

use crate::proto::Proto;
use crate::qc::boot::{compile, compiler, run};
use crate::qc::compile::compile_chunk;
use crate::qc::primitives::register;
use crate::qc::reader::read_all;
use crate::value::Value;
use crate::vm::Vm;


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
    ("(let ((s 0)) (for (i 1 100) (set! s (+ s i))) s)", "5050"),
    ("(let ((s 0)) (for (i 10 1 -3) (set! s (+ (* s 100) i))) s)", "10070401"),
    ("(let ((i 0)) (while #t (if (= i 7) (break)) (set! i (+ i 1))) i)", "7"),
    ("(let ((f nil)) (for (i 1 10) (let ((j i)) (set! f (fn () j)) (if (= j 4) (break)))) (f))", "4"),
    ("(let ((fs (list))) (for (i 1 3) (put! fs i (fn () i))) (+ ((get fs 1)) ((get fs 3))))", "4"),
    ("(let ((c 0)) (for (i 1 3) (for (j 1 10) (if (> j i) (break)) (set! c (+ c 1)))) c)", "6"),
    ("(define (root n) (for (i 1 100) (if (= (* i i) n) (return i))) -1) (root 49)", "7"),
    ("(define (f) (return) 5) (f)", "nil"),
    ("(let ((o (table))) (put! o \"k\" 5) (put! o \"m\" (fn (self x) (+ (get self \"k\") x))) (send o \"m\" 3))", "8"),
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
fn programs_run_the_same_from_the_bootstrap_and_the_generated_compiler() {
    let mut vm = vm();
    let qc = compiler(&mut vm).unwrap();
    for &(src, want) in PROGRAMS {
        let boot = compile_chunk(&mut vm, &read_all(src.as_bytes()).unwrap(), "main").unwrap();
        let generated = compile(&mut vm, qc, src.as_bytes(), "main").unwrap();
        assert!(same_tree(&generated, &boot), "the program's functions: {src}");
        assert_eq!(result(&mut vm, boot), want, "bootstrap: {src}");
        assert_eq!(result(&mut vm, generated), want, "generated: {src}");
    }
}

fn same_tree(a: &Proto, b: &Proto) -> bool {
    a.protos.len() == b.protos.len() && a.protos.iter().zip(&b.protos).all(|(x, y)| same_tree(x, y))
}

/// forms.qc's results, as text.
fn listed(vm: &mut Vm, list: Value) -> Vec<String> {
    let items = vm.items(list);
    items.into_iter().map(|v| String::from_utf8_lossy(&vm.print_value(v)).into_owned()).collect()
}

/// A test program's list of results, compiled to bytecode and natively (`install`).
fn alike(src: &[u8], install: fn(&mut Vm) -> Result<Value, Value>, want: &[&str]) {
    let mut vm = vm();
    let boot = compile_chunk(&mut vm, &read_all(src).unwrap(), "test").unwrap();
    let bytecode = run(&mut vm, boot).unwrap()[0];
    vm.registry.push(bytecode);
    assert_eq!(listed(&mut vm, bytecode), want, "bytecode");
    let native = install(&mut vm).unwrap();
    assert_eq!(listed(&mut vm, native), want, "native");
}

#[test]
fn loop_and_call_forms_run_alike_natively_and_as_bytecode() {
    alike(include_bytes!("forms.qc"), crate::qc::native::forms::install, &["15", "6", "5", "7", "10070401", "7", "true", "8"]);
}

#[test]
fn derived_forms_run_alike_natively_and_as_bytecode() {
    alike(include_bytes!("dsl.qc"), crate::qc::native::dsl::install, &["3", "10", "21", "10", "26", "3", "zero", "unknown", "2", "6", "8", "25"]);
}

#[test]
fn defnatives_are_vm_natives_over_the_arguments_in_place() {
    let mut vm = vm();
    crate::qc::native::dsl::install(&mut vm).unwrap();
    for &(name, f) in crate::qc::native::dsl::NATIVES {
        vm.register_native(name, f);
    }
    let src = b"(list (hyp2 5 12) (len (list* (spread 7 8 9))) (hyp2 1 2 3) (count-args 4 5 nil))";
    let p = compile_chunk(&mut vm, &read_all(src).unwrap(), "test").unwrap();
    let v = run(&mut vm, p).unwrap()[0];
    vm.registry.push(v);
    assert_eq!(listed(&mut vm, v), ["169", "4", "5", "35"]);
}

#[test]
fn varargs_multiple_values_and_goto_run_alike_natively_and_as_bytecode() {
    alike(include_bytes!("values.qc"), crate::qc::native::values::install, &["4", "3", "7", "78", "true", "true", "12", "3", "9", "2"]);
}

#[test]
fn errors_name_the_line_and_the_operand_as_lua_does() {
    let cases = [
        ("(define (f t%3) (at 7 (get t%3 \"k\"))) (f nil)", "chunk:7: attempt to index a nil value (local 't')"),
        ("(at 2 (+ 1 (get undefined-g \"x\")))", "chunk:2: attempt to index a nil value (global 'undefined-g')"),
        ("(let ((t (table))) (at 4 ((get t \"insert\") 1)))", "chunk:4: attempt to call a nil value (field 'insert')"),
        ("(let ((t (table))) (at 5 (send t \"m\")))", "chunk:5: attempt to call a nil value (method 'm')"),
    ];
    for (src, want) in cases {
        let mut vm = vm();
        let p = compile_chunk(&mut vm, &read_all(src.as_bytes()).unwrap(), "chunk").unwrap();
        assert_eq!(run(&mut vm, p).unwrap_err(), want, "{src}");
    }
}
