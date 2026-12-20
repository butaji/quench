//! QuenchCode end to end on the VM: programs compiled by the bootstrap and by the generated
//! compiler (the native seed) run alike, with one function tree.

use crate::proto::Proto;
use crate::qc::boot::{bootstrap, compile, pinned_compiler, run};
use crate::qc::primitives::register;
use crate::value::Value;
use crate::vm::Vm;


const PROGRAMS: &[(&str, &str)] = &[
    // The first integer above the signed 48-bit payload needs a heap box.
    ("(define (wide x y) (and (= (int+ x y) (+ x y)) (= (int- x y) (- x y)) (= (int* y x) (* y x)))) (wide 140737488355328 1)", "true"),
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
    // The vararg views: the count, an argument by a constant or computed index, the rest from one on.
    ("(define (f ...) (+ (* (nargs) 100) (get-va 2))) (f 1 nil 3)", "303"),
    ("(define (f ...) (nargs)) (f nil nil)", "2"),
    ("(define (f i ...) (get-va i)) (f 1 10 20)", "20"),
    ("(define (f ...) (= (get-va 3) nil)) (f 1 2)", "true"),
    ("(define (g ...) (+ (* (nargs) 10) (get-va 0))) (define (f ...) (call* g (va-from 1))) (f 1 2 3)", "22"),
    ("(define (g ...) (+ (* (nargs) 10) (get-va 0))) (define (f ...) (g (va-from 1))) (f 1 2 3)", "12"),
    ("(define (h ...) (va-from 2)) (define (k ...) (nargs)) (call* k (h 1 2 3 4))", "2"),
    ("(define (h ...) (return* 7 (va-from 9))) (define (k ...) (nargs)) (call* k (h 1 2))", "1"),
    // letrec*: inits in order, every name visible in each init (mutual recursion), an unset name is nil.
    ("(letrec* ((ev? (fn (n) (if (= n 0) #t (od? (- n 1))))) (od? (fn (n) (if (= n 0) #f (ev? (- n 1)))))) (ev? 10))", "true"),
    ("(letrec* ((a 1) (b (+ a 1)) (c (fn () (+ a b)))) (c))", "3"),
    ("(letrec* ((a (fn () b)) (b 2)) (a))", "2"),
    ("(letrec* ((a b) (b 2)) a)", "nil"),
    ("(letrec* ((f (fn (n) (if (= n 0) 1 (* n (f (- n 1))))))) (f 5))", "120"),
    ("(let ((o (table))) (put! o \"k\" 5) (put! o \"m\" (fn (self x) (+ (get self \"k\") x))) (send o \"m\" 3))", "8"),
];

/// Pure table updates: the bootstrap lowers them in place where the value is unique, the generated
/// compiler copies; both give the same values.
const PURE_PROGRAMS: &[(&str, &str)] = &[
    ("(define (fill t i n) (if (> i n) t (fill (conj t (* i i)) (+ i 1) n))) (get (fill (list) 1 5) 5)", "25"),
    ("(let ((a (list 1 2)) (b (assoc a 1 9))) (.. (get a 1) (get b 1)))", "19"),
    ("(let ((a (assoc (table) \"k\" 3))) (get (assoc a \"k\" 4) \"k\"))", "4"),
];

fn vm() -> Vm {
    let mut vm = Vm::new();
    register(&mut vm);
    vm
}

#[test]
fn prototype_builders_are_vm_local_and_root_constants_across_collection() {
    use crate::qc::primitives::{constant, proto_new, take_proto};

    fn start(vm: &mut Vm, source: &[u8], literal: &[u8]) -> Value {
        let name = vm.string(source);
        let h = proto_new(vm, &[name, Value::int(0), Value::FALSE, name]).unwrap();
        let k = vm.string(literal);
        constant(vm, &[h, k]).unwrap();
        h
    }

    let mut first = vm();
    let h1 = start(&mut first, b"first.qc", b"first constant");
    let mut second = vm();
    let h2 = start(&mut second, b"second.qc", b"second constant");
    assert_eq!(h1, h2);
    first.collect();
    second.collect();

    let p1 = take_proto(&mut first, h1).expect("first VM keeps its builder");
    let p2 = take_proto(&mut second, h2).expect("second VM keeps its builder");
    assert_eq!(p1.source, "first.qc");
    assert_eq!(p2.source, "second.qc");
    assert_eq!(first.str_bytes(p1.consts[0]).unwrap(), b"first constant");
    assert_eq!(second.str_bytes(p2.consts[0]).unwrap(), b"second constant");
}

/// The first result of running `p`, printed (tables as "table").
fn result(vm: &mut Vm, p: Proto) -> String {
    let v = run(vm, p).unwrap().first().copied().unwrap_or(Value::NIL);
    if crate::qc::vm_heap::kind(v) == crate::vm::Name::KindTable { "table".into() } else { String::from_utf8_lossy(&vm.print_value(v)).into_owned() }
}

#[test]
fn programs_run_the_same_from_the_bootstrap_and_the_generated_compiler() {
    let mut vm = vm();
    let qc = pinned_compiler(&mut vm).unwrap();
    for &(src, want) in PROGRAMS {
        let boot = bootstrap(&mut vm, src.as_bytes(), "main").unwrap();
        let generated = compile(&mut vm, qc, src.as_bytes(), "main").unwrap();
        assert!(same_tree(&generated, &boot), "the program's functions: {src}");
        assert_eq!(result(&mut vm, boot), want, "bootstrap: {src}");
        assert_eq!(result(&mut vm, generated), want, "generated: {src}");
    }
}

fn same_tree(a: &Proto, b: &Proto) -> bool {
    a.protos.len() == b.protos.len() && a.protos.iter().zip(&b.protos).all(|(x, y)| same_tree(x, y))
}

#[test]
fn persistent_block_updates_leave_the_input_intact() {
    let mut vm = vm();
    let original = crate::qc::boot::source(&mut vm, b"1 2").unwrap();
    let changed = crate::qc::primitives::assoc(&mut vm, &[original, Value::int(1), Value::int(3)]).unwrap();
    let extended = crate::qc::primitives::conj(&mut vm, &[changed, Value::int(4)]).unwrap();
    assert_eq!(vm.items(original), [Value::int(1), Value::int(2)]);
    assert_eq!(vm.items(changed), [Value::int(3), Value::int(2)]);
    assert_eq!(vm.items(extended), [Value::int(3), Value::int(2), Value::int(4)]);
}

#[test]
fn pure_updates_in_place_and_copying_agree() {
    let mut vm = vm();
    let qc = pinned_compiler(&mut vm).unwrap();
    for &(src, want) in PURE_PROGRAMS {
        let boot = bootstrap(&mut vm, src.as_bytes(), "main").unwrap();
        let hosted = compile(&mut vm, qc, src.as_bytes(), "main").unwrap();
        assert_eq!(result(&mut vm, boot), want, "in place: {src}");
        assert_eq!(result(&mut vm, hosted), want, "copying: {src}");
    }
}

/// forms.qc's results, as text.
fn listed(vm: &mut Vm, list: Value) -> Vec<String> {
    let items = vm.items(list);
    items.into_iter().map(|v| String::from_utf8_lossy(&vm.print_value(v)).into_owned()).collect()
}

/// A test program's list of results, compiled to bytecode (by the bootstrap and by the generated
/// compiler) and natively (`install`).
fn alike(src: &[u8], install: fn(&mut Vm) -> Result<Value, Value>, want: &[&str]) {
    let mut vm = vm();
    let qc = pinned_compiler(&mut vm).unwrap();
    for (by, p) in [("bootstrap", bootstrap(&mut vm, src, "test")), ("generated", compile(&mut vm, qc, src, "test"))] {
        let bytecode = run(&mut vm, p.unwrap()).unwrap()[0];
        vm.root_forever(bytecode);
        assert_eq!(listed(&mut vm, bytecode), want, "{by}");
    }
    let native = install(&mut vm).unwrap();
    assert_eq!(listed(&mut vm, native), want, "native");
}

#[test]
fn loop_and_call_forms_run_alike_natively_and_as_bytecode() {
    let depth = (crate::vm::STACK_SLOTS + 1).to_string();
    alike(crate::qc::native::forms::SOURCES[0].1.as_bytes(), crate::qc::native::forms::install, &["15", "6", "5", "7", "10070401", "7", "true", "8", &depth, &depth, "true", "false"]);
}

#[test]
fn varargs_multiple_values_and_goto_run_alike_natively_and_as_bytecode() {
    alike(crate::qc::native::values::SOURCES[0].1.as_bytes(), crate::qc::native::values::install, &["4", "3", "7", "78", "true", "true", "12", "3", "9", "2", "351", "2"]);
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
        let p = bootstrap(&mut vm, src.as_bytes(), "chunk").unwrap();
        assert_eq!(run(&mut vm, p).unwrap_err(), want, "{src}");
    }
}
