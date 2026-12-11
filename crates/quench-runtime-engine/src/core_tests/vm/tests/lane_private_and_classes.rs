//! VM regressions: lane private and classes.

use super::*;

/// The program source of `private_data_fields_keep_distinct_homes_and_duplicate_values_in_both_modes`.
const PRIVATE_DATA_FIELDS_KEEP_DISTINCT_HOMES_AND_DUPLICATE_VALUES_IN_BOTH_MODES_SOURCE: &str = r#"
class Base {constructor(object){return object}}
function make(){return class extends Base {#x;constructor(object,value){super(object);this.#x=value}read(){return this.#x}write(value){this.#x=value}evaluate(){return eval('this.#x')}}}
const A=make(),B=make();
for(const object of [Object.freeze({}),Object.seal({}),Object.preventExtensions({})]) {
 let rejected;
 try{new A(object,1)}catch(error){rejected=error instanceof TypeError}
 if(!rejected)throw Error('private field added to a non-extensible object');
}
for(const object of [{},[],function(){},Object.create(null)]) {
 new A(object,1);new B(object,2);
 if(A.prototype.read.call(object)!==1||B.prototype.read.call(object)!==2)throw Error('aliased class home');
 A.prototype.write.call(object,3);let duplicate;
 try{new A(object,4)}catch(error){duplicate=error.message}
 if(duplicate!=='Cannot initialize #x twice on the same object')throw Error('duplicate error');
 if(A.prototype.read.call(object)!==3||B.prototype.read.call(object)!==2)throw Error('duplicate overwrote data');
 if(A.prototype.evaluate.call(object)!==3||B.prototype.evaluate.call(object)!==2)throw Error('private eval home');
}
"#;

#[test]
fn private_data_fields_keep_distinct_homes_and_duplicate_values_in_both_modes() {
    let source = PRIVATE_DATA_FIELDS_KEEP_DISTINCT_HOMES_AND_DUPLICATE_VALUES_IN_BOTH_MODES_SOURCE;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "private-field-identity.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "private-field-identity.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-private-data-{}-{}",
            std::process::id(),
            program.specialized
        ));
        program.write_binary(&path).unwrap();
        let decoded = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
        Vm::new(TestHost::default()).execute(&decoded).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn private_brands_follow_field_initialization_in_original_and_decoded_programs() {
    let source = r#"
class Instance {#field=1;#method(){}get #accessor(){return 2}static has(object){return [#field in object,#method in object,#accessor in object]}}
if(Instance.has(Instance.prototype).join(',')!=='false,false,false')throw Error('prototype branded');
if(Instance.has(new Instance()).join(',')!=='true,true,true')throw Error('instance missing brand');
class Static {static before=[#field in this,#method in this,#accessor in this];static #field=1;static #method(){}static get #accessor(){return 2}static after=[#field in this,#method in this,#accessor in this]}
if(Static.before.join(',')!=='false,true,true'||Static.after.join(',')!=='true,true,true')throw Error('static ordering');
class Base {constructor(object){return object}}
class Stamp extends Base {#x=7;static has(object){return #x in object}static read(object){return object.#x}}
if(Stamp.has(Stamp.prototype))throw Error('prototype already stamped');
new Stamp(Stamp.prototype);
if(!Stamp.has(Stamp.prototype)||Stamp.read(Stamp.prototype)!==7)throw Error('prototype stamp missing');
"#;
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let program = compile(source, "private-brand-initialization.js").unwrap();
        Vm::new(TestHost::default()).execute(&program).unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-private-brands-{}-{}",
            std::process::id(),
            program.specialized
        ));
        program.write_binary(&path).unwrap();
        let decoded = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
        Vm::new(TestHost::default()).execute(&decoded).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn constant_field_initializers_evaluate_in_the_constructor() {
    // Literal and literal-container initializers evaluate inline: order, signed zero, fresh
    // containers per instance, `__proto__` keys, setters on the prototype and derived classes.
    let source = r#"
      const out = [];
      let order = [];
      const key = (k) => (order.push(k), k);
      class Base { constructor() { out.push(Object.keys(this).join("+")); } }
      class A extends Base {
        n = -0; s = "str"; b = !0; u = void 0; arr = [1, "two", null]; obj = { a: 1, "b-c": 2, __proto__: null };
        [key("computed")] = 5; later = this.n; #p = 7; e = [];
        constructor(x) { super(); this.x = x; }
        get p() { return this.#p; }
      }
      class B { set s(v) { out.push("setter"); } }
      class C extends B { s = 1; }
      class D { y = 1; constructor(y) { out.push(this.y); } }
      for (let i = 0; i < 3; i++) {
        const a = new A(i), a2 = new A(i);
        out.push(Object.is(a.n, -0), a.s, a.b, a.u, a.arr.join("/"), a.arr !== a2.arr, a.e !== a2.e, Object.getPrototypeOf(a.obj) === null, a.obj["b-c"]);
        out.push(Object.keys(a).join(","), a.computed, Object.is(a.later, -0), a.p, Object.getOwnPropertyDescriptor(a, "s").writable);
        const c = new C(); out.push(c.s, Object.getOwnPropertyNames(c).join());
        out.push(new D(5).y);
      }
      out.push(order.join());
      print(out.join("|"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "class-field-constants.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "||true|str|true||1/two/|true|true|true|2|n,s,b,u,arr,obj,computed,later,e,x|5|true|7|true|1|s|1|1|||true|str|true||1/two/|true|true|true|2|n,s,b,u,arr,obj,computed,later,e,x|5|true|7|true|1|s|1|1|||true|str|true||1/two/|true|true|true|2|n,s,b,u,arr,obj,computed,later,e,x|5|true|7|true|1|s|1|1|computed"
        ]
    );
}

/// The `source` text of `function_field_initializers_keep_their_scope_and_activation`.
const FUNCTION_FIELD_INITIALIZERS_KEEP_THEIR_SCOPE_AND_ACTIVATION_SOURCE: &str = r#"
      const out = [];
      const tag = "outer";
      class Base { hello() { return "base-hello"; } }
      class A extends Base {
        get = () => this.v;
        shadow = () => tag;
        nt = () => typeof new.target;
        ev = () => eval("typeof tag");
        sup = () => super.hello();
        fn = function () { return this === undefined ? "u" : typeof this; };
        named = () => 1;
        constructor(v) { super(); this.v = v; }
      }
      class B {
        shadow = () => tag;
        self = () => this;
        constructor(tag) { this.p = tag; }
      }
      class C { inc = () => ++this.n; n = 0; }
      const e = "outer-e", x = "outer-x";
      class M { own = (e, ...rest) => e + rest.length; reads = (y) => x + y; constructor(e, x) { this.e = e; } }
      for (let i = 0; i < 3; i++) {
        const a = new A(i), a2 = new A(i + 10);
        out.push(a.get(), a2.get(), a.shadow(), a.nt(), a.ev(), a.sup(), a.fn(), a.fn.call(5), a.named.name, a.get.name, a.get !== a2.get);
        const b = new B("ctor-param");
        out.push(b.shadow(), b.self() === b, b.p, Object.keys(b).join());
        const c = new C(); c.inc(); out.push(c.inc(), c.n);
        const m = new M("ctor-e", "ctor-x"); out.push(m.own("arg", 1, 2), m.reads("!"), m.e);
      }
      print(out.join("|"));
    "#;

#[test]
fn function_field_initializers_keep_their_scope_and_activation() {
    // Arrow and function initializers evaluate inline unless the constructor binds a name
    // they read (their own parameters aside), or they read `new.target` or call `eval`.
    let source = FUNCTION_FIELD_INITIALIZERS_KEEP_THEIR_SCOPE_AND_ACTIVATION_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "class-field-functions.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "0|10|outer|undefined|string|base-hello|object|number|named|get|true|outer|true|ctor-param|shadow,self,p|2|2|arg2|outer-x!|ctor-e|1|11|outer|undefined|string|base-hello|object|number|named|get|true|outer|true|ctor-param|shadow,self,p|2|2|arg2|outer-x!|ctor-e|2|12|outer|undefined|string|base-hello|object|number|named|get|true|outer|true|ctor-param|shadow,self,p|2|2|arg2|outer-x!|ctor-e"
        ]
    );
}

#[test]
fn lane_in_place_steps_keep_private_brands_and_field_definitions() {
    // Private fields, brand checks and class field definitions run in place; Proxy and
    // frozen receivers, double initialization and named field functions stay exact.
    let source = r#"
      const out = [];
      class Base { constructor(o) { if (o) return o; } }
      class Stamp extends Base { #s = 1; static has(o) { return #s in o; } static get(o) { return o.#s; } }
      class P { #a = 1; #b; #m() { return this.#a; } constructor(x) { this.#b = x; } read() { return [this.#a, this.#b, this.#m()].join(":"); } static isP(o) { try { o.#a; return true; } catch (e) { return e.constructor.name; } } }
      for (let i = 0; i < 3; i++) {
        out.push(new P(i).read(), P.isP(new P(1)), P.isP({}));
        const target = {}; new Stamp(target); out.push(Stamp.has(target), Stamp.get(target));
        try { new Stamp(target); } catch (e) { out.push(e.constructor.name); }
        const proxy = new Proxy({}, {}); new Stamp(proxy); out.push(Stamp.has(proxy));
        class F extends Base { x = 1; y = 2; }
        const frozen = Object.freeze({}); try { new F(frozen); } catch (e) { out.push(e.constructor.name); }
        const seen = []; const prox = new Proxy({}, { defineProperty(t, k, d) { seen.push(k); return Reflect.defineProperty(t, k, d); } });
        new F(prox); out.push(seen.join("+"), Object.keys(new F()).join());
        class N { f = function () {}; g = () => {}; ["h"] = class {}; } const n = new N(); out.push(n.f.name, n.g.name, n.h.name);
      }
      print(out.join("|"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-private-fields.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "1:0:1|true|TypeError|true|1|TypeError|true|TypeError|x+y|x,y|f|g|h|1:1:1|true|TypeError|true|1|TypeError|true|TypeError|x+y|x,y|f|g|h|1:2:1|true|TypeError|true|1|TypeError|true|TypeError|x+y|x,y|f|g|h"
        ]
    );
}

const PRIVATE_FACTORIES_SOURCE: &str = r#"
      const out = [];
      class Solo {
        #solo = 1;
        static read(o) { return o.#solo; }
      }
      const mixin = (Base) => class extends Base { #mix = 2; static mix(o) { return o.#mix; } };
      function factory(n) { return class { #fac = n; static fac(o) { return o.#fac; } }; }
      class Outer {
        #outer = 3;
        static nest() { return class { #inner = 4; static both(o, i) { return o.#outer + i.#inner; } }; }
      }
      class Ev { #ev = 5; read() { return eval("this.#ev"); } plain(o) { return o.#ev; } }
      const solo = new Solo();
      const outer = new Outer();
      const ev = new Ev();
      let total = 0;
      for (let i = 0; i < 3000; i++) {
        const M = mixin(Object);
        const F = factory(i);
        const N = Outer.nest();
        total += Solo.read(solo) + M.mix(new M()) + F.fac(new F()) + N.both(outer, new N()) + ev.plain(ev);
      }
      out.push(total);
      const F1 = factory(1), F2 = factory(2);
      try { F1.fac(new F2()); out.push("leak"); } catch (e) { out.push(e.constructor.name); }
      const M1 = mixin(Object), M2 = mixin(Object);
      try { M1.mix(new M2()); out.push("leak"); } catch (e) { out.push(e.constructor.name); }
      const N1 = Outer.nest(), N2 = Outer.nest();
      try { N1.both(outer, new N2()); out.push("leak"); } catch (e) { out.push(e.constructor.name); }
      try { Solo.read({}); out.push("leak"); } catch (e) { out.push(e.constructor.name); }
      try { Solo.read(outer); out.push("leak"); } catch (e) { out.push(e.constructor.name); }
      out.push(ev.read(), ev.plain(ev));
      try { ev.plain(solo); out.push("leak"); } catch (e) { out.push(e.constructor.name); }
      let after = 0;
      for (let i = 0; i < 2000; i++) after += Solo.read(solo) + N1.both(outer, new N1());
      out.push(after);
      print(out.join("|"));
    "#;

#[test]
fn lane_private_class_factories_keep_other_classes_sites() {
    // Class factories and mixins evaluated on every iteration share only their own names: a
    // top-level class's sites, and an outer class's name read from a class nested in it and
    // evaluated each time, keep answering from shapes, while each factory class still refuses
    // another evaluation's objects. Eval code that sees a name shares that name alone.
    let source = PRIVATE_FACTORIES_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-private-class-factories.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["4543500|TypeError|TypeError|TypeError|TypeError|TypeError|5|5|TypeError|16000"]
    );
    assert!(private_name_unique(&vm, "solo"));
    assert!(private_name_unique(&vm, "outer"));
    assert!(!private_name_unique(&vm, "inner"));
    assert!(!private_name_unique(&vm, "mix"));
    assert!(!private_name_unique(&vm, "fac"));
    assert!(!private_name_unique(&vm, "ev"));
}

const CONSTANT_FIELD_RUNS_SOURCE: &str = r#"
        const out = [];
        class A { a = 1; b = "two"; c; d = false; constructor(n) { this.n = n; } }
        let a; for (let i = 0; i < 300; i++) a = new A(i);
        out.push(Object.keys(a).join(""), [a.a, a.b, a.c, a.d, a.n].join("|"));
        a.a = 9; delete a.b;
        const a2 = new A(1);
        out.push(Object.keys(a2).join(""), a2.a, a2.b);
        const log = [];
        Object.defineProperty(A.prototype, "b", { set(v) { log.push(v); }, get() { return "proto"; }, configurable: true });
        let as; for (let i = 0; i < 50; i++) as = new A(i);
        out.push(log.length, as.b, Object.getOwnPropertyDescriptor(as, "b").writable);
        let saved, seen;
        function boom(o) { saved = o; seen = Object.keys(o).join(""); throw new Error("boom"); }
        class T { a = 1; b = 2; c = 3; d = boom(this); e = 5; }
        let caught = 0; for (let i = 0; i < 100; i++) { try { new T(); } catch (e) { caught++; } }
        out.push(caught, seen, saved.a + saved.b + saved.c, "e" in saved);
        function Other() {}
        Other.prototype.tag = "o";
        let rc; for (let i = 0; i < 100; i++) rc = Reflect.construct(A, [i], Other);
        out.push(rc.tag, Object.keys(rc).join(""), rc.b, rc instanceof A);
        const NT = new Proxy(function () {}, { get(t, k, r) { return k === "prototype" ? Other.prototype : Reflect.get(t, k, r); } });
        let pr; for (let i = 0; i < 100; i++) pr = Reflect.construct(A, [i], NT);
        out.push(Object.keys(pr).join(""), pr.tag, pr.a, pr.n);
        class S extends A { e = 5; f = 6; constructor() { super(7); this.g = 8; } }
        let s; for (let i = 0; i < 100; i++) s = new S();
        out.push(Object.keys(s).join(""), s.a + s.e + s.f + s.g + s.n);
        class B { constructor(o) { return o; } }
        class E extends B { x = 1; y = 2; z = 3; constructor(o) { super(o); } }
        const target = { x: 10, y: 20, z: 30 };
        let okE = true;
        for (let i = 0; i < 100; i++) {
            target.x = -i; target.y = "s";
            const r = new E(target);
            okE = okE && r === target && r.x === 1 && r.y === 2 && r.z === 3;
        }
        out.push(okE, Object.keys(target).join(""));
        function make(v) { return class { p = 1; q = "q"; r = null; constructor() { this.v = v; } }; }
        let okM = true;
        for (let i = 0; i < 30; i++) {
            const C = make(i);
            for (let j = 0; j < 5; j++) {
                const o = new C();
                okM = okM && Object.keys(o).join("") === "pqrv" && o.p === 1 && o.q === "q" && o.r === null && o.v === i;
            }
        }
        out.push(okM);
        class L {
            f0 = 0; f1 = 1; f2 = 2; f3 = 3; f4 = 4; f5 = 5; f6 = 6; f7 = 7; f8 = 8; f9 = 9;
            f10 = 10; f11 = 11; f12 = 12; f13 = 13; f14 = 14; f15 = 15; f16 = 16; f17 = 17; f18 = 18; f19 = 19;
        }
        let l; for (let i = 0; i < 100; i++) l = new L();
        out.push(Object.keys(l).length, Object.keys(l)[19], Object.values(l).reduce((x, y) => x + y, 0));
        class One { only = 4; ["oth" + "er"] = 2; }
        let one; for (let i = 0; i < 100; i++) one = new One();
        out.push(Object.keys(one).join(""), one.only + one.other);
        class M { a = 1; b = 2; c = [3]; d = 4; }
        let m; for (let i = 0; i < 100; i++) m = new M();
        out.push(Object.keys(m).join(""), m.c[0] + m.d);
        class PB { #m() { return 1; } a = 1; b = 2; get m() { return this.#m(); } }
        let pb; for (let i = 0; i < 100; i++) pb = new PB();
        out.push(Object.keys(pb).join(""), pb.m);
        print(out.join(" "));
    "#;

// `rc instanceof A` is false: `Reflect.construct(A, _, Other)` gives `rc` `Other.prototype` (V8 agrees).
const CONSTANT_FIELD_RUNS_EXPECTED: &str = concat!(
    "abcdn 1|two||false|299 abcdn 1 two 0 two true 100 abc 6 false o abcdn two false ",
    "abcdn o 1 99 abcdnefg 27 true xyz true 20 f19 190 onlyother 6 abcd 7 ab 1",
);

#[test]
fn constant_field_runs_are_skipped_only_on_receivers_that_hold_them() {
    // A base class constructor's run of two or more leading constant fields is skipped
    // (`Op::ConstantFieldsHeld` and a `JumpTrue` past its defines) where the receiver was made
    // holding it; anything else runs the defines. Exact for a prototype setter of the same name, a
    // throw in a later initializer that saved the receiver, another `new.target` (a subclass's
    // `super()`, `Reflect.construct`, a Proxy), classes evaluated many times, a run longer than
    // a receiver is given, a run of one, private brands, and a derived class's fields on an
    // object its base returned, which already holds them.
    let source = CONSTANT_FIELD_RUNS_SOURCE;
    let expected = CONSTANT_FIELD_RUNS_EXPECTED;
    let program = Engine::specialize(source, "constant-field-skips.js").unwrap();

    assert_constant_field_skips(&program);

    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        use super::super::call_out::counts::{CONSTANT_FIELD_SKIPS, take};
        take(&CONSTANT_FIELD_SKIPS);
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), [expected], "{mode:?}");
        assert!(
            take(&CONSTANT_FIELD_SKIPS) > 0,
            "{mode:?}: no run was skipped"
        );
    }
}

/// The skip of each base class constructor's run of constant fields, as the residual program compiles it.
fn assert_constant_field_skips(program: &quench_runtime::ResidualProgram) {
    // The skip opens each base class constructor's run of two or more, a test then a jump past
    // the run's last define; a run of one, a derived class's initializer and every function
    // without a run have none.
    program.compile_released();
    let skips = count_constant_field_skips(program);
    // A, T, M, PB, the made class and L.
    assert_eq!(skips, 6);
}

/// The number of constant field defines whose run skips the test and jump.
fn count_constant_field_skips(program: &quench_runtime::ResidualProgram) -> usize {
    let mut skips = 0;
    for function in (0..program.function_count()).filter_map(|index| program.function_get(index)) {
        let code = function.instructions().collect::<Vec<_>>();
        let tests = code
            .iter()
            .enumerate()
            .filter(|(_, instruction)| {
                instruction.op() == quench_runtime::bytecode::Op::ConstantFieldsHeld
            })
            .map(|(pc, _)| pc)
            .collect::<Vec<_>>();
        if function.constant_fields.len() < 2 {
            assert!(
                tests.is_empty(),
                "{} constant fields, {} tests",
                function.constant_fields.len(),
                tests.len()
            );
            continue;
        }
        assert_eq!(tests.len(), 1);
        assert_constant_field_run(function, &code, tests[0]);
        skips += 1;
    }
    skips
}

/// Checks the run a test at `test` opens: a jump past its defines, which are one per preshaped field.
fn assert_constant_field_run(
    function: &quench_runtime::bytecode::Function,
    code: &[quench_runtime::bytecode::WideInstruction],
    test: usize,
) {
    let jump = code[test + 1];
    assert_eq!(jump.op(), quench_runtime::bytecode::Op::JumpTrue);
    let end = jump.jump_target() as usize;
    let defines = code[test..end]
        .iter()
        .filter(|instruction| instruction.op() == quench_runtime::bytecode::Op::DefineField)
        .count();
    assert_eq!(
        defines,
        function
            .constant_fields
            .len()
            .min(quench_runtime::bytecode::PRESHAPED_FIELDS)
    );
    assert_eq!(
        code[end - 1].op(),
        quench_runtime::bytecode::Op::DefineField
    );
}
