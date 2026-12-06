//! VM regressions: lane construction layouts.

use super::*;

#[test]
fn declared_number_fields_seed_their_slot_type_at_the_first_add() {
    let program = Engine::specialize_typescript(
        "class V { x: number = 0; y: number = 0; }\nvar v = new V();\n",
        "declared-number-fields.ts",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    // Tracking must be on before the first construction for its add to seed the slot.
    vm.core.heap.track_slot_representations(&vm.shape_layouts());
    vm.execute(&program).unwrap();
    let global = |vm: &mut Vm, name: &str| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.core.realm.globals, atom).unwrap()
    };
    let v = global(&mut vm, "v");
    let x = vm.intern_atom("x");
    let shape = vm.core.heap.object(v).unwrap().shape();
    let slot = vm.shape_slot(shape, x).unwrap();
    assert_eq!(
        vm.core.heap.slot_type(shape, slot),
        quench_runtime::typed_ir::Type::NUMBER
    );

    // The seed is not a proof: a string store widens the slot through the ordinary join, and reads
    // of both fields stay correct.
    // A later Script of the same realm: `Vm::execute` installs a fresh realm for each program.
    vm.eval_script_source(
        &program,
        "v.x = \"text\";\nvar ok = v.x === \"text\" && v.y === 0;\n",
        "declared-number-fields-widen.js",
    )
    .unwrap();
    assert_eq!(global(&mut vm, "ok"), Value::TRUE);
    assert_eq!(
        vm.core.heap.slot_type(shape, slot),
        quench_runtime::typed_ir::Type::ANY
    );
}

#[test]
fn declared_null_fields_seed_their_slot_type_at_the_first_add() {
    let program = Engine::specialize_typescript(
        "class N { next: null = null; n: number = 0; }\nvar v = new N();\n",
        "declared-null-fields.ts",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.core.heap.track_slot_representations(&vm.shape_layouts());
    vm.execute(&program).unwrap();
    let global = |vm: &mut Vm, name: &str| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.core.realm.globals, atom).unwrap()
    };
    let v = global(&mut vm, "v");
    let next = vm.intern_atom("next");
    let shape = vm.core.heap.object(v).unwrap().shape();
    let slot = vm.shape_slot(shape, next).unwrap();
    assert_eq!(
        vm.core.heap.slot_type(shape, slot),
        quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Null)
    );

    // The declared null is a seed, not a proof: a number store widens the slot through the join.
    // A later Script of the same realm: `Vm::execute` installs a fresh realm for each program.
    vm.eval_script_source(
        &program,
        "v.next = 1;\nvar ok = v.next === 1 && v.n === 0;\n",
        "declared-null-fields-widen.js",
    )
    .unwrap();
    assert_eq!(global(&mut vm, "ok"), Value::TRUE);
    assert_eq!(
        vm.core.heap.slot_type(shape, slot),
        quench_runtime::typed_ir::Type::ANY
    );
}

const DECLARED_LAYOUTS_SOURCE: &str = r#"
        class P { x: number; y: number; constructor(a: number) { this.y = a; this.x = a + 1; } }
        class Q { a: number; b: string = (globalThis.seen = Object.keys(this).join() + '|' + ('c' in this) + '|' + this.hasOwnProperty('a')); c: number; }
        class R extends P { z: number; constructor() { super(1); } }
        const out: string[] = [];
        for (let i = 0; i < 50; i++) { const p = new P(i); out.push(Object.keys(p).join() + '=' + p.x + ',' + p.y); }
        new Q();
        const r = new R();
        globalThis.first = new P(1);
        globalThis.second = new P(2);
        globalThis.kept = [out[0], out[49], (globalThis as any).seen, Object.keys(r).join(), Object.keys(new Q()).join()].join(';');
    "#;

#[test]
fn declared_class_layouts_allocate_receivers_without_showing_fields_early() {
    // `x` and `y` are a layout (`DeclaredLayout`): receivers are made holding them. `Q`'s `b`
    // initializer observes the receiver, so its layout is `a` alone and `c` is defined after it.
    let source = DECLARED_LAYOUTS_SOURCE;
    let program = Engine::specialize_typescript(source, "declared-layouts.ts").unwrap();
    let declared = program
        .declared_types
        .as_deref()
        .expect("a typed program keeps its declarations");
    let start = |name: &str| source.find(name).unwrap() as u32;
    let names = |class: &str| {
        declared.declared_layout(start(class)).map(|names| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        names("class P"),
        Some(vec!["x".to_string(), "y".to_string()])
    );
    assert_eq!(names("class Q"), Some(vec!["a".to_string()]));
    assert_eq!(names("class R"), None);
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        assert_declared_layouts_in_mode(&program, mode);
    }
}

/// One run of the declared-layout program in `mode`: its output, and the layout each receiver
/// is allocated with from birth.
fn assert_declared_layouts_in_mode(
    program: &quench_runtime::ResidualProgram,
    mode: quench_runtime::ExecutionMode,
) {
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(mode);
    vm.execute(program).unwrap();
    let kept = vm.intern_atom("kept");
    let kept = vm.own_property(vm.core.realm.globals, kept).unwrap();
    let joined = vm.to_string(program, kept).unwrap();
    assert_eq!(&*joined, "x,y=1,0;x,y=50,49;a|false|true;x,y,z;a,b,c");
    let first = vm.intern_atom("first");
    let first = vm.own_property(vm.core.realm.globals, first).unwrap();
    let second = vm.intern_atom("second");
    let second = vm.own_property(vm.core.realm.globals, second).unwrap();
    let shape = |vm: &Vm, value| vm.object_data(value).map(|object| object.shape());
    assert!(shape(&vm, first).is_some());
    // One layout from birth.
    assert_eq!(shape(&vm, first), shape(&vm, second));
}

const CONSTANT_FIELDS_SOURCE: &str = r#"
        const out = [];
        class P { a = 1; b = "s"; c = null; d; e = -2.5; f = true; constructor(x) { this.g = x; } }
        let p; for (let i = 0; i < 200; i++) p = new P(i);
        out.push(Object.keys(p).join(""), String(p.a) + p.b + p.c + p.d + p.e + p.f + p.g);
        globalThis.first = new P(1);
        globalThis.second = new P(2);
        const log = [];
        Object.defineProperty(P.prototype, "a", { set(v) { log.push(v); }, get() { return "proto"; }, configurable: true });
        const ps = new P(3);
        out.push(log.length, ps.a, ps.hasOwnProperty("a"));
        class D extends P { h = 7; constructor() { super(5); this.i = 8; } }
        let d; for (let i = 0; i < 200; i++) d = new D();
        out.push(Object.keys(d).join(""), Object.getPrototypeOf(d) === D.prototype, d.h + d.i + d.g);
        function Other() {}
        Other.prototype.tag = "o";
        let rc; for (let i = 0; i < 200; i++) rc = Reflect.construct(P, [i], Other);
        out.push(rc.tag, Object.keys(rc).join(""), Object.getPrototypeOf(rc) === Other.prototype, rc instanceof P);
        const traps = [];
        const NT = new Proxy(function () {}, { get(t, k, r) { traps.push(String(k)); return k === "prototype" ? Other.prototype : Reflect.get(t, k, r); } });
        const pr = Reflect.construct(P, [9], NT);
        out.push(traps.join(), Object.keys(pr).join(""), pr.tag, pr.g);
        let saved, seen;
        function boom(o) { saved = o; seen = Object.keys(o).join("") + ("d" in o); throw new Error("boom"); }
        class T { a = 1; b = 2; c = boom(this); d = 4; }
        let caught = 0; for (let i = 0; i < 50; i++) { try { new T(); } catch (e) { caught++; } }
        out.push(caught, seen, Object.keys(saved).join(""), saved.b);
        function make() { return class { x = 1; y = "y"; z; }; }
        const made = [];
        for (let i = 0; i < 20; i++) { const C = make(); made.push(new C(), new C()); }
        out.push(
            made.every(o => Object.keys(o).join("") === "xyz" && o.x === 1 && o.y === "y" && o.z === undefined),
            Object.getPrototypeOf(made[0]) !== Object.getPrototypeOf(made[2]),
            Object.getPrototypeOf(made[0]) === Object.getPrototypeOf(made[1]),
        );
        class N { 0 = 1; x = 2; }
        class PR { __proto__ = 5; y = 1; }
        class DU { a = 1; a = 2; b = 3; }
        class SK { "my-key" = 1; plain = "v"; }
        const n = new N(), pro = new PR(), du = new DU(), sk = new SK();
        out.push(Object.keys(n).join(","), Object.keys(pro).join(","), pro.__proto__, Object.getPrototypeOf(pro) === PR.prototype,
            Object.keys(du).join(","), du.a, Object.keys(sk).join(","), sk["my-key"]);
        class PM { #p = 1; a = 1; get p() { return this.#p; } }
        class PM2 { a = 1; #q() { return 4; } b = 2; get q() { return this.#q(); } }
        const pm = new PM(), pm2 = new PM2();
        out.push(Object.keys(pm).join(""), pm.p, Object.keys(pm2).join(""), pm2.q);
        class ST { static s = 1; a = "a"; static t = 2; b = 0; }
        const st = new ST();
        out.push(Object.keys(st).join(""), ST.s + ST.t);
        globalThis.bigs = [];
        class Big { a = 1; b = 2; c = "c"; constructor(n) { this.d = n; this.e = n; this.f = n; this.g = typeof n; this.h = n + 0.5; } }
        let big; for (let i = 0; i < 3000; i++) { big = new Big(i); if (i % 100 === 0) bigs.push(big); }
        globalThis.Big = Big;
        globalThis.P = P;
        out.push(Object.keys(big).join(""), big.h + big.a);
        print(out.join(" "));
    "#;

const CONSTANT_FIELDS_AFTER: &str = r#"
        const ok = bigs.length === 30
            && bigs.every((o, k) => o.d === k * 100 && o.h === k * 100 + 0.5 && o.c === "c" && Object.keys(o).join("") === "abcdefgh");
        const again = new P(4);
        print([ok, first.b + second.e, Object.keys(again).join(""), again.a, again.g].join(" "));
    "#;

const CONSTANT_FIELDS_EXPECTED: &str = concat!(
    "abcdefg 1snullundefined-2.5true199 0 1 true abcdefghi true 20 o abcdefg true false ",
    "prototype abcdefg o 9 50 abfalse ab 2 true true true 0,x __proto__,y 5 true a,b 2 ",
    "my-key,plain 1 a 1 ab 4 ab 3 abcdefgh 3000.5",
);

#[test]
fn constant_class_fields_allocate_receivers_in_their_layout() {
    // A base class's leading fields whose initializers are absent or primitive constants
    // (`bytecode::ConstantField`) give its receivers their layout and values at allocation;
    // their defines still run and find each in place. Exact for another `new.target` (a
    // subclass's `super()`, `Reflect.construct`, a Proxy), a prototype setter, a throw in a
    // later initializer that saved the receiver, classes evaluated many times, numeric,
    // `__proto__`, repeated and string-literal keys, private elements, static fields and a
    // receiver whose constructor adds more (its learned storage reserved first).
    let source = CONSTANT_FIELDS_SOURCE;
    // After collections, which evacuate the reserved runs of the survivors and forget the
    // layouts, the survivors keep their values and new receivers take the layout again.
    let after = CONSTANT_FIELDS_AFTER;
    let expected = CONSTANT_FIELDS_EXPECTED;
    let program = Engine::specialize(source, "constant-fields.js").unwrap();

    // The layouts the compiler kept: each base class's leading run, which stops at a key or an
    // initializer outside it; a derived class has none. They survive the encoding.
    assert_kept_layouts_round_trip(&program);

    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        assert_constant_fields_in_mode(&program, after, expected, mode);
    }
}

/// The kept layouts are the expected leading runs, the constant values hold, and the layouts
/// survive an encode and decode.
fn assert_kept_layouts_round_trip(program: &quench_runtime::ResidualProgram) {
    let kept = constant_field_layouts(program);
    for layout in ["a,b,c,d,e,f", "a,b", "a", "my-key,plain", "a,b,c"] {
        assert!(
            kept.iter().any(|kept| kept == layout),
            "{layout} in {kept:?}"
        );
    }
    assert!(
        !kept
            .iter()
            .any(|kept| kept.contains('h') || kept.contains('0') || kept.contains("__proto__")),
        "{kept:?}"
    );
    assert_constant_field_values(program);
    let bytes: quench_runtime::KeptBytes = Rc::new(program.encode_trusted());
    let decoded = quench_runtime::ResidualProgram::decode_trusted(bytes).unwrap();
    let mut round = constant_field_layouts(&decoded);
    let mut original = kept.clone();
    round.sort();
    original.sort();
    assert_eq!(round, original);
}

/// The layouts `program` keeps: the field atoms of each function with constant fields, joined.
fn constant_field_layouts(program: &quench_runtime::ResidualProgram) -> Vec<String> {
    program.compile_released();
    (0..program.function_count())
        .filter_map(|index| program.function_get(index))
        .filter(|function| !function.constant_fields.is_empty())
        .map(|function| {
            function
                .constant_fields
                .iter()
                .map(|field| program.atoms[field.atom as usize].to_string())
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect::<Vec<_>>()
}

/// The constant field values of the program's first class with six constant fields, in declaration order.
fn assert_constant_field_values(program: &quench_runtime::ResidualProgram) {
    let p = (0..program.function_count())
        .filter_map(|index| program.function_get(index))
        .find(|function| function.constant_fields.len() == 6)
        .unwrap();
    let values = p
        .constant_fields
        .iter()
        .map(|field| field.value)
        .collect::<Vec<_>>();
    let s = values[1];
    assert!(
        matches!(s, quench_runtime::bytecode::FieldConstant::String(atom) if &program.atoms[atom as usize] == "s")
    );
    assert_eq!(
        values[0],
        quench_runtime::bytecode::FieldConstant::Number(1.0)
    );
    assert_eq!(
        values[2..],
        [
            quench_runtime::bytecode::FieldConstant::Null,
            quench_runtime::bytecode::FieldConstant::Undefined,
            quench_runtime::bytecode::FieldConstant::Number(-2.5),
            quench_runtime::bytecode::FieldConstant::Boolean(true),
        ]
    );
}

/// One run of the program and its follow-up in `mode`: the values, layouts and output it must give.
fn assert_constant_fields_in_mode(
    program: &quench_runtime::ResidualProgram,
    rest: &str,
    expected: &str,
    mode: quench_runtime::ExecutionMode,
) {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_execution_mode(mode);
    vm.execute(program).unwrap();
    let global = |vm: &mut Vm, name: &str| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.core.realm.globals, atom).unwrap()
    };
    // One layout from birth.
    let first = global(&mut vm, "first");
    let second = global(&mut vm, "second");
    let shape = |vm: &Vm, value| vm.object_data(value).map(|object| object.shape());
    assert!(shape(&vm, first).is_some());
    assert_eq!(shape(&vm, first), shape(&vm, second));
    if mode == quench_runtime::ExecutionMode::Interpreted {
        // The receiver's eight values, three of them its layout's, are what the next learns.
        let big = global(&mut vm, "Big");
        assert_eq!(vm.learned_receiver_slots(big), Some(8));
    }
    vm.collect_slow(&program, false);
    vm.collect_slow(&program, true);
    // A later Script of the same realm: `Vm::execute` installs a fresh realm for each program.
    vm.eval_script_source(program, rest, "constant-fields-after.js")
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [expected, "true s-2.5 abcdefg 1 4"]
    );
}
