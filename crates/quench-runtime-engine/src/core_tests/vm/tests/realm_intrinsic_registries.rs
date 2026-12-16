//! VM regressions: realm intrinsic registries.

use super::*;

#[test]
fn in_loop_callee_bindings_retire_only_when_the_realm_changes() {
    let program = Engine::specialize(
        "globalThis.kept = function value() { return 7; };",
        "callee-proof-realm.js",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let original = vm.realm.globals;
    let atom = vm.lookup_atom("kept").unwrap();
    let callee = vm.own_property(original, atom).unwrap();
    vm.in_loop_call_target(&program, callee).unwrap();
    vm.switch_realm_global(original);
    assert!(vm.call.targets.iter().any(|entry| entry.callee == callee));
    let foreign = vm.create_realm_global(&program).unwrap();
    vm.switch_realm_global(foreign);
    assert!(call_targets_unbound(&vm));
    assert!(vm.in_loop_call_target(&program, callee).is_none());
    assert_eq!(
        vm.call_value(&program, callee, Value::UNDEFINED, &[])
            .unwrap(),
        Value::number(7.0)
    );
    assert_eq!(
        vm.realm.globals, foreign,
        "cross-realm return restores its caller"
    );
    assert!(call_targets_unbound(&vm));
    vm.switch_realm_global(original);
    assert!(vm.in_loop_call_target(&program, callee).is_some());
}

/// Whether no in-loop call target names a callee.
fn call_targets_unbound(vm: &Vm) -> bool {
    vm.call
        .targets
        .iter()
        .all(|entry| entry.callee.is_undefined())
}

#[test]
fn realm_lexical_state_follows_the_active_global_and_stays_rooted() {
    let mut vm = Vm::new(TestHost::default());
    let first_global = vm.object();
    let second_global = vm.object();
    vm.realm.globals = first_global;
    let first_binding = vm.intern_atom("firstRealmBinding");
    declare_global_lexical(&mut vm, "firstRealmBinding", 1.0);

    assert_eq!(vm.switch_realm_global(second_global), first_global);
    assert_global_lexical_absent(&vm, first_binding);
    let second_binding = vm.intern_atom("secondRealmBinding");
    declare_global_lexical(&mut vm, "secondRealmBinding", 2.0);

    let program = Engine::specialize("print(0);", "realm-switch.js").unwrap();
    vm.collect_now(&program);
    assert!(vm.heap.is_live(first_global));
    assert!(vm.heap.is_live(second_global));

    assert_eq!(vm.switch_realm_global(first_global), second_global);
    assert_global_lexical_bound(&vm, first_binding, 1.0);
    assert_global_lexical_absent(&vm, second_binding);

    vm.switch_realm_global(second_global);
    assert_global_lexical_bound(&vm, second_binding, 2.0);
}

/// Declares a lexical binding `name` in the active realm's global scope with its initial value.
fn declare_global_lexical(vm: &mut Vm, name: &str, value: f64) {
    let program = Engine::specialize(&format!("let {name} = {value};"), "realm-lexical.js").unwrap();
    vm.execute(&program).unwrap();
}

fn assert_global_lexical_bound(vm: &Vm, binding: quench_runtime::bytecode::Atom, value: f64) {
    assert!(vm.realm.declares(binding));
    assert_eq!(
        vm.realm.binding(binding),
        Some(Value::number(value))
    );
}

fn assert_global_lexical_absent(vm: &Vm, binding: quench_runtime::bytecode::Atom) {
    assert!(!vm.realm.declares(binding));
}

/// The intrinsic objects one realm registers in the engine's realm registries.
#[derive(Clone, Copy)]
struct RealmIntrinsicObjects {
    global: Value,
    error_prototype: Value,
    iterator_prototype: Value,
    regexp_constructor: Value,
    regexp_prototype: Value,
    segmenter_prototype: Value,
}

impl RealmIntrinsicObjects {
    fn new(vm: &mut Vm) -> Self {
        Self {
            global: vm.object(),
            error_prototype: vm.object(),
            iterator_prototype: vm.object(),
            regexp_constructor: vm.object(),
            regexp_prototype: vm.object(),
            segmenter_prototype: vm.object(),
        }
    }

    fn objects(self) -> [Value; 6] {
        [
            self.global,
            self.error_prototype,
            self.iterator_prototype,
            self.regexp_constructor,
            self.regexp_prototype,
            self.segmenter_prototype,
        ]
    }

    fn register(self, vm: &mut Vm) {
        let intrinsics = &mut vm.realm.intrinsics;
        intrinsics
            .builtin_prototypes
            .insert((self.global, Native::TypeError), self.error_prototype);
        intrinsics.iterator_prototypes.insert(
            self.global,
            IteratorRealmPrototypes {
                helper: self.iterator_prototype,
                wrapper: self.iterator_prototype,
                generator: self.iterator_prototype,
                async_generator: self.iterator_prototype,
            },
        );
        intrinsics.regexp_intrinsics.insert(
            self.global,
            RegExpIntrinsics::new(self.regexp_constructor, self.regexp_prototype),
        );
        intrinsics.set_intl(
            self.global,
            quench_runtime::vm::IntlIntrinsic::SegmenterPrototype,
            self.segmenter_prototype,
        );
    }

    fn assert_registered(self, vm: &Vm) {
        let intrinsics = &vm.realm.intrinsics;
        assert_eq!(
            intrinsics
                .builtin_prototypes
                .get(&(self.global, Native::TypeError)),
            Some(&self.error_prototype)
        );
        assert_eq!(
            intrinsics
                .iterator_prototypes
                .get(&self.global)
                .map(|prototypes| prototypes.generator),
            Some(self.iterator_prototype)
        );
        assert_eq!(
            intrinsics
                .regexp_intrinsics
                .get(&self.global)
                .map(|regexp| (regexp.constructor, regexp.prototype)),
            Some((self.regexp_constructor, self.regexp_prototype))
        );
        assert_eq!(
            intrinsics.intl(
                self.global,
                quench_runtime::vm::IntlIntrinsic::SegmenterPrototype,
            ),
            Some(self.segmenter_prototype)
        );
    }
}

#[test]
fn realm_intrinsic_registries_keep_each_realm_rooted() {
    let mut vm = Vm::new(TestHost::default());
    let first = RealmIntrinsicObjects::new(&mut vm);
    let second = RealmIntrinsicObjects::new(&mut vm);
    first.register(&mut vm);
    second.register(&mut vm);

    let program = Engine::specialize("print(0);", "realm-intrinsics.js").unwrap();
    vm.collect_now(&program);

    for object in first.objects().into_iter().chain(second.objects()) {
        assert!(vm.heap.is_live(object));
    }
    first.assert_registered(&vm);
    second.assert_registered(&vm);
}

/// The guest source of `primitive_intrinsic_prototypes_survive_global_replacement_realms_and_collection`.
const REALM_PRIMITIVE_SETUP_SOURCE: &str = r#"
      globalThis.savedPrimitives={constructors:[Number,Boolean,Symbol,BigInt,String],values:[17,true,Symbol('original'),19n,'text']};
      savedPrimitives.prototypes=savedPrimitives.constructors.map(constructor=>constructor.prototype);
      for(const prototype of savedPrimitives.prototypes)prototype.originalReceiver=function(){'use strict';return this;};
      for(const name of ['Number','Boolean','Symbol','BigInt','String'])globalThis[name]=function Replacement(){};
    "#;

/// The guest source of `primitive_intrinsic_prototypes_survive_global_replacement_realms_and_collection`.
const REALM_PRIMITIVE_CHECK_SOURCE: &str = r#"
      for(let i=0;i<savedPrimitives.values.length;i++){
        const value=savedPrimitives.values[i],prototype=savedPrimitives.prototypes[i];
        if(value.originalReceiver()!==value||value.valueOf()!==value)throw Error('primitive receiver or prototype changed');
        if(Object.getPrototypeOf(Object(value))!==prototype)throw Error('boxed intrinsic prototype changed');
      }
      if((19n).toString()!=='19'||(17).toString()!=='17'||true.toString()!=='true')throw Error('primitive formatting changed');
    "#;

#[test]
fn primitive_intrinsic_prototypes_survive_global_replacement_realms_and_collection() {
    let setup = REALM_PRIMITIVE_SETUP_SOURCE;
    let check = REALM_PRIMITIVE_CHECK_SOURCE;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source: setup,
            name: "primitive-intrinsics.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(setup, "primitive-intrinsics.js").unwrap(),
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.execute(&program).unwrap();
        let original = vm.realm.globals;
        let other = vm.create_realm_global(&program).unwrap();
        vm.switch_realm_global(other);
        vm.eval_global_script_named(&program, setup, false, "foreign-primitive-intrinsics.js")
            .unwrap();
        vm.collect_now(&program);
        vm.eval_global_script_named(&program, check, false, "foreign-primitive-check.js")
            .unwrap();
        vm.switch_realm_global(original);
        vm.collect_now(&program);
        vm.eval_global_script_named(&program, check, false, "original-primitive-check.js")
            .unwrap();
    }
}

#[test]
fn synthesized_throws_class_setup_and_using_use_the_realm_intrinsics() {
    // The compiler's own TypeError and ReferenceError throws, class prototype setup and
    // `using` declarations call the realm's intrinsics, not whatever binding of the same name
    // is in scope (`INTRINSIC_TYPE_ERROR_BINDING` and its siblings). Expected output is Node's
    // (v26.12).
    for (source, expected) in synthesized_throws_cases() {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.execute(&Engine::specialize(source, "intrinsic-names.js").unwrap())
            .unwrap();
        assert_eq!(output.borrow().as_slice(), [expected]);
    }
}

fn synthesized_throws_cases() -> [(&'static str, &'static str); 3] {
    [
        synthesized_throws_case_1(),
        synthesized_throws_case_2(),
        synthesized_throws_case_3(),
    ]
}

fn synthesized_throws_case_1() -> (&'static str, &'static str) {
    (
        r#"const out = [];
{
  class TypeError { constructor(m) { this.fake = m; } }
  const c = 1;
  try { c = 2; } catch (e) { out.push(e instanceof globalThis.TypeError, e.fake === undefined, e.constructor.name); }
  try { const { a } = null; } catch (e) { out.push(e instanceof globalThis.TypeError, e.fake === undefined); }
  try { (function () { const [x] = undefined; })(); } catch (e) { out.push(e instanceof globalThis.TypeError, e.fake === undefined); }
}
print(JSON.stringify(out));
"#,
        r#"[true,true,"TypeError",true,true,true,true]"#,
    )
}

fn synthesized_throws_case_2() -> (&'static str, &'static str) {
    (
        r#"const out = [];
{
  const Object = { setPrototypeOf() { out.push("fake setPrototypeOf"); } };
  class B { static s() { return 1; } }
  class A extends B {}
  out.push(A.s(), globalThis.Object.getPrototypeOf(A) === B);
  class N extends null {}
  out.push(globalThis.Object.getPrototypeOf(N.prototype) === null);
}
const realSet = Object.setPrototypeOf;
Object.setPrototypeOf = function () { out.push("patched"); return realSet.apply(this, arguments); };
class C extends Array {}
out.push(new C() instanceof Array);
Object.setPrototypeOf = realSet;
{
  class DisposableStack { constructor() { out.push("fake stack"); } }
  try {
    { using r = { [Symbol.dispose]() { out.push("disposed"); } }; out.push("in"); }
  } catch (e) { out.push("E:" + e.constructor.name); }
}
print(JSON.stringify(out));
"#,
        r#"[1,true,true,true,"in","disposed"]"#,
    )
}

fn synthesized_throws_case_3() -> (&'static str, &'static str) {
    (
        r#"const out = [];
{
  const ReferenceError = function () { this.fake = 1; };
  try { (function () { super_delete: { } })(); } catch (e) {}
  try { eval("f() = 1"); } catch (e) { out.push(e instanceof globalThis.ReferenceError, e.fake === undefined); }
  class P { m() { try { delete super.x; } catch (e) { out.push(e instanceof globalThis.ReferenceError, e.fake === undefined); } } }
  new P().m();
}
print(JSON.stringify(out));
"#,
        r#"[true,true,true,true]"#,
    )
}

#[test]
fn builtin_rows_preserve_realm_identity_order_and_descriptors() {
    let source = r#"
        const realm = new ShadowRealm();
        const check = `(() => {
            const array = Array.prototype;
            const names = Object.getOwnPropertyNames(String)
                .filter(n => n === 'fromCharCode' || n === 'fromCodePoint' || n === 'raw');
            const pi = Object.getOwnPropertyDescriptor(Math, 'PI');
            return names.join() === 'fromCharCode,fromCodePoint,raw' &&
                String.fromCharCode(65) + String.fromCodePoint(66) + String.raw({raw:['C']}) === 'ABC' &&
                array.values === array[Symbol.iterator] && array.map.length === 1 &&
                !pi.enumerable && !pi.configurable && !pi.writable && pi.value === Math.PI;
        })()`;
        if (!eval(check) || !realm.evaluate(check)) throw Error('builtin rows');
        realm.evaluate('Array.prototype.values.marker = 1; String.raw.marker = 2');
        if (Array.prototype.values.marker || String.raw.marker) throw Error('shared realm method');
        if (!realm.evaluate('Array.prototype[Symbol.iterator].marker === 1 && String.raw.marker === 2'))
            throw Error('lost private method');
    "#;
    let program = Engine::specialize(source, "builtin-rows.js").unwrap();
    quench_runtime::Runtime::new(quench_runtime::SystemHost)
        .execute(&program)
        .unwrap();
}

#[test]
fn pending_intrinsics_survive_replacement_and_preserve_global_order() {
    let source = r#"
        const keys = Object.getOwnPropertyNames(globalThis);
        globalThis.Int16Array = 7;
        delete globalThis.Uint16Array;
        const desc = Object.getOwnPropertyDescriptor(globalThis, "Int32Array");
        const names = Object.getOwnPropertyNames(globalThis);
        console.log(Int16Array, "Uint16Array" in globalThis, desc.value === Int32Array,
            desc.writable, desc.configurable, desc.enumerable,
            names.join(",") === keys.filter(x => x !== "Uint16Array").join(","));
        const saved = Int32Array;
        globalThis.Int32Array = null;
        console.log(new saved(3).length, globalThis.Int32Array === null);
    "#;
    assert_eq!(
        printed(source, "pending.js"),
        ["7 false true true true false true", "3 true"]
    );
}
