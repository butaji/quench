//! The closed-world facts of small scripts and of a benchmark program: call targets, numbers,
//! class sets, fixed arrays, host operations, and the gate.
//!
//! The engine-layer test harness still sits in quench-runtime-engine, so the core crate runs the
//! facts tests directly.

use quench_runtime::bytecode::ResidualProgram;
use quench_runtime::compile::aot_facts::{analyze, Class};
use quench_runtime::typed_ir::{Representation, Type};
use quench_runtime::Engine;
use quench_runtime::ValueType;

fn atom_of(program: &ResidualProgram, text: &str) -> u32 {
    program.atoms.iter().position(|atom| &atom[..] == text).expect("an atom with that name") as u32
}

fn program(source: &str) -> ResidualProgram {
    Engine::specialize(source, "aot-facts.js").unwrap()
}

/// The id of the function named `name`.
fn function_named(program: &ResidualProgram, name: &str) -> u32 {
    let named = |id: usize| {
        program.with_record(id, |function| {
            function.name.is_some_and(|atom| {
                let text: &str = program.atoms[atom as usize].as_ref();
                text == name
            })
        })
    };
    (0..program.function_count()).find(|&id| named(id)).expect("a function with that name") as u32
}

fn body_of(facts: &quench_runtime::compile::aot_facts::AotFacts, class: u32, atom: u32) -> u32 {
    facts.field_type_on(class, atom).and_then(Type::body_index).unwrap_or_else(|| panic!("class {class} field stores a body"))
}

#[test]
fn a_global_function_called_by_name_is_its_call_target() {
    let program = program("function f() { return 1; } function g() { return f(); } g();");
    let facts = analyze(&program);
    let f = function_named(&program, "f");
    assert!(facts.call_targets.values().any(|&target| target == f));
}

#[test]
fn a_binding_written_twice_names_no_call_target() {
    let program = program(
        "var f = function () { return 1; }; f = function () { return 2; }; \
         function g() { return f(); } g();",
    );
    let facts = analyze(&program);
    let g = function_named(&program, "g");
    assert!(!facts.call_targets.keys().any(|&(function, _)| function == g));
}

#[test]
fn a_program_that_can_eval_has_no_facts() {
    let program = program("function f() { return 1; } f(); eval('1');");
    assert!(analyze(&program).is_empty());
}

#[test]
fn a_new_of_a_global_constructor_is_its_construct_target() {
    let program = program("function P(x) { this.x = x; } function make() { return new P(2); } make();");
    let facts = analyze(&program);
    let (p, make) = (function_named(&program, "P"), function_named(&program, "make"));
    assert!(facts.construct_targets.iter().any(|(&(function, _), &target)| function == make && target == p));
    assert!(!facts.call_targets.values().any(|&target| target == p), "a construction is no plain call target");
}

#[test]
fn an_int32_register_is_proven_int32() {
    let program = program("function n(a) { var i = 0; i = i | 3; return i; }");
    let facts = analyze(&program);
    let id = function_named(&program, "n");
    let numbers = facts.function_facts(id).numbers();
    assert!(numbers.is_some_and(|numbers| numbers.contains(&Some(Representation::Int32))));
}

#[test]
fn a_field_takes_the_join_of_its_stores_through_reads_and_returns() {
    let program = program("function T(n) { this.link = null; this.count = 0; this.next = n; }
        T.prototype.run = function () { this.count = this.count | 1; return this.next; };
        function S() { this.current = null; }
        S.prototype.go = function () { this.current = new T(null); while (this.current != null) { this.current = this.current.run(); } };
        new S().go();");
    let facts = analyze(&program);
    let nullable_object = Type::DIRECT_OBJECT_FAMILY.join(Type::language(ValueType::Null));
    assert_eq!(facts.field_type(atom_of(&program, "count")), Type::INT32);
    assert_eq!(facts.field_type(atom_of(&program, "link")), Type::language(ValueType::Null));
    assert_eq!(facts.field_type(atom_of(&program, "current")), nullable_object);
}

#[test]
fn a_field_takes_the_type_of_the_argument_its_constructor_is_called_with() {
    let program = program("function P(v) { this.v = v; } function mk() { return new P(3); } mk(); mk();");
    let facts = analyze(&program);
    assert_eq!(facts.field_type(atom_of(&program, "v")), Type::INT32);
}

#[test]
fn a_prototype_method_is_a_constant_field_and_call_target() {
    let program = program("function F() {} F.prototype.m = function m() { return 1; }; var f = new F(); f.m();");
    let facts = analyze(&program);
    let (f, m) = (function_named(&program, "F"), function_named(&program, "m"));
    assert!(facts.prototype_fields(f).contains(&atom_of(&program, "m")));
    assert_eq!(facts.field_type(atom_of(&program, "m")), Type::function_body(m));
}

#[test]
fn a_closed_class_layout_keeps_int32_and_nullable_fields() {
    let program = program("function T() { this.n = 0; this.next = null; } function mk(t) { var x = new T(); x.next = t; } mk(new T());");
    let facts = analyze(&program);
    let t = function_named(&program, "T");
    let layout = facts.layout(t);
    assert!(layout.iter().any(|(atom, ty)| *atom == atom_of(&program, "n") && *ty == Type::INT32), "{layout:?}");
    assert!(layout.iter().any(|(atom, ty)| *atom == atom_of(&program, "next")
        && ty.is_subtype(Type::DIRECT_OBJECT_FAMILY.join(Type::language(ValueType::Null)))), "{layout:?}");
}

#[test]
fn a_closed_receiver_set_resolves_each_own_method() {
    let program = program("function A() {} A.prototype.run = function ra() { return 1; };
        function B() {} B.prototype.run = function rb() { return 2; };
        function go(t) { return t.run(); } go(new A()); go(new B());");
    let facts = analyze(&program);
    let go = function_named(&program, "go");
    let (a, b) = (function_named(&program, "ra"), function_named(&program, "rb"));
    let sets = facts.closed_call_sets(go);
    assert!(sets.iter().any(|(_, bodies)| bodies.contains(&a) && bodies.contains(&b)), "{sets:?}");
}

#[test]
fn a_filled_literal_array_has_an_int32_element_type() {
    let program = program("function T() { this.a = [0, 0, 0, 0]; } function f() { var t = new T(); t.a[0] = 1; t.a[1] = 2; } f();");
    let facts = analyze(&program);
    assert_eq!(facts.element_type(atom_of(&program, "a")), Type::INT32, "{:?}", facts.element_types);
}

#[test]
fn four_task_classes_keep_their_set_through_a_constructor_field_and_dispatch() {
    let program = program("
        function A() {} A.prototype.run = function ra() { return 1; };
        function B() {} B.prototype.run = function rb() { return 2; };
        function C() {} C.prototype.run = function rc() { return 3; };
        function D() {} D.prototype.run = function rd() { return 4; };
        function T(task) { this.task = task; }
        function go(task) { var t = new T(task); return t.task.run(); }
        go(new A()); go(new B()); go(new C()); go(new D());");
    let facts = analyze(&program);
    let (t, go) = (function_named(&program, "T"), function_named(&program, "go"));
    let set = facts.field_class_on(t, atom_of(&program, "task")).expect("the task field's class set");
    let Class::Set { classes, .. } = set else { panic!("four classes, not {set:?}") };
    assert_eq!(classes.count_ones(), 4, "{set:?}");
    let bodies: Vec<u32> = ["ra", "rb", "rc", "rd"].iter().map(|name| function_named(&program, name)).collect();
    let sets = facts.closed_call_sets(go);
    assert!(sets.iter().any(|(_, closed)| closed.len() == 4 && bodies.iter().all(|body| closed.contains(body))), "{sets:?}");
}

#[test]
fn a_new_array_keeps_its_length_and_element_types_through_a_field() {
    let program = program("
        function T() { this.a = new Array(4); this.b = new Array(6); this.next = null; }
        function f() { var t = new T(); t.a[0] = 1; t.a[1] = 2; t.b[0] = t; t.b[1] = null; t.c = t.b[0]; }
        f();");
    let facts = analyze(&program);
    let t = function_named(&program, "T");
    let a = facts.array(atom_of(&program, "a")).expect("the int32 array");
    assert_eq!((a.length, a.element), (Some(4), Type::INT32), "{a:?}");
    let b = facts.array(atom_of(&program, "b")).expect("the object array");
    assert_eq!(b.length, Some(6), "{b:?}");
    assert!(b.element.is_subtype(Type::DIRECT_OBJECT_FAMILY.join(Type::language(ValueType::Null))), "{b:?}");
    assert_eq!(b.class, Class::One { class: t, proven: true }, "the element's own class");
    assert_eq!(facts.field_class_on(t, atom_of(&program, "c")), Some(Class::One { class: t, proven: false }),
        "an element read back keeps its class");
}

#[test]
fn known_host_operations_are_proven_calls() {
    let program = program("
        function f(x) { return Math.log(x) + Math.pow(2, 3) + Math.sqrt(4); }
        function g() { console.log(1); new Error('e'); return Date.now() + new Array(3).length; }
        f(2); g();");
    let facts = analyze(&program);
    let audit = facts.audit();
    assert!(facts.host_calls() >= 6, "{audit:?} host {}", facts.host_calls());
    assert_eq!(audit.unproven_calls(), 0, "{audit:?}");
    let f = function_named(&program, "f");
    assert!(facts.function_facts(f).numbers().is_some(), "Math operations define Numbers");
}

#[test]
fn richards_closes_its_classes_arrays_and_task_dispatch() {
    let base = std::fs::read_to_string("../../quench-bench/js-engine-benchmark/v8-v7/base.js").unwrap();
    let richards = std::fs::read_to_string("../../quench-bench/js-engine-benchmark/v8-v7/richards.js").unwrap();
    let program = Engine::specialize(&format!("{base}\n{richards}"), "richards.js").unwrap();
    let facts = analyze(&program);
    let scheduler = function_named(&program, "Scheduler");
    let tcb = function_named(&program, "TaskControlBlock");
    let packet = function_named(&program, "Packet");
    let tasks: Vec<u32> = ["IdleTask", "DeviceTask", "WorkerTask", "HandlerTask"].iter().map(|name| function_named(&program, name)).collect();
    let classes: Vec<u32> = [scheduler, tcb, packet].into_iter().chain(tasks.iter().copied()).collect();
    assert_richards_layouts(&program, &facts, &classes, packet);
    assert_richards_fields(&program, &facts, scheduler, tcb, packet);
    assert_richards_arrays(&program, &facts, tcb);
    assert_richards_dispatch(&program, &facts, &tasks);
    let audit = facts.audit();
    let name = |atom: u32| program.atoms.get(atom as usize).map_or("?", |name| name.as_ref()).to_string();
    eprintln!("S2 audit {audit:?}; fixed arrays {:?}", facts.arrays.iter().map(|(atom, array)| (name(*atom), *array)).collect::<Vec<_>>());
    assert!(audit.closed_sets >= 1, "{audit:?}");
    assert!(audit.proven_fields >= 200, "{audit:?}");
    assert!(audit.unproven_calls() <= 20, "{audit:?}");
}

/// The seven richards classes have a layout, and every field but `Packet.a1` is typed (not any).
fn assert_richards_layouts(program: &ResidualProgram, facts: &quench_runtime::compile::aot_facts::AotFacts, classes: &[u32], packet: u32) {
    let name = |atom: u32| program.atoms.get(atom as usize).map_or("?", |name| name.as_ref()).to_string();
    for &class in classes {
        let layout = facts.layout(class);
        assert!(!layout.is_empty(), "class {class} has a layout");
        eprintln!("layout {class}: {}", layout.iter().map(|(atom, ty)| format!("{}={ty:?}", name(*atom))).collect::<Vec<_>>().join(", "));
        // `Packet.a1`, the payload word the handler copies, is still the name's `any`: reported, not hidden.
        if class != packet {
            for (atom, ty) in layout {
                assert_ne!(*ty, Type::ANY, "class {class} field {} is any", name(*atom));
            }
        }
    }
}

/// The scheduler, task block and packet fields carry the types their stores prove.
fn assert_richards_fields(program: &ResidualProgram, facts: &quench_runtime::compile::aot_facts::AotFacts, scheduler: u32, tcb: u32, packet: u32) {
    for field in ["id", "priority", "state"] {
        assert_eq!(facts.field_type_on(tcb, atom_of(program, field)), Some(Type::INT32), "TaskControlBlock.{field}");
    }
    assert_eq!(facts.field_type_on(packet, atom_of(program, "kind")), Some(Type::INT32), "Packet.kind");
    for field in ["queueCount", "holdCount"] {
        assert_eq!(facts.field_type_on(scheduler, atom_of(program, field)), Some(Type::NUMBER), "Scheduler.{field}");
    }
}

/// `blocks` is six nullable task blocks; `a2` is four numbers; `task` is the four task classes.
fn assert_richards_arrays(program: &ResidualProgram, facts: &quench_runtime::compile::aot_facts::AotFacts, tcb: u32) {
    let blocks = facts.array(atom_of(program, "blocks")).expect("Scheduler.blocks is a fixed array");
    assert_eq!(blocks.length, Some(6), "{blocks:?}");
    let nullable = Type::DIRECT_OBJECT_FAMILY.join(Type::language(ValueType::Null)).join(Type::language(ValueType::Undefined));
    assert!(blocks.element.is_subtype(nullable), "{blocks:?}");
    let a2 = facts.array(atom_of(program, "a2")).expect("Packet.a2 is a fixed array");
    assert_eq!(a2.length, Some(4), "{a2:?}");
    assert!(a2.element.is_subtype(Type::NUMBER), "Packet.a2 elements are numbers: {a2:?}");
    let task = facts.field_class_on(tcb, atom_of(program, "task")).expect("TaskControlBlock.task's class set");
    assert_eq!(task.set().map(|set| set.count_ones()), Some(4), "{task:?}");
}

/// `this.task.run` is the four task classes' own `run` methods, as one closed set.
fn assert_richards_dispatch(program: &ResidualProgram, facts: &quench_runtime::compile::aot_facts::AotFacts, tasks: &[u32]) {
    let run = atom_of(program, "run");
    let bodies: Vec<u32> = tasks.iter().map(|class| body_of(facts, *class, run)).collect();
    let sets: Vec<(u32, Vec<u32>)> = (0..program.function_count() as u32).flat_map(|id| facts.closed_call_sets(id)).collect();
    assert!(sets.iter().any(|(_, closed)| closed.len() == 4 && bodies.iter().all(|body| closed.contains(body))), "task.run {sets:?}");
    eprintln!("closed sets {sets:?}");
}
