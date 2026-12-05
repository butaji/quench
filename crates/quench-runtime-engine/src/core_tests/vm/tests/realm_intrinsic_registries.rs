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
    assert!(vm.call_targets.iter().any(|entry| entry.callee == callee));
    let foreign = vm.create_realm_global(&program).unwrap();
    vm.switch_realm_global(foreign);
    assert!(
        vm.call_targets
            .iter()
            .all(|entry| entry.callee.is_undefined())
    );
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
    assert!(
        vm.call_targets
            .iter()
            .all(|entry| entry.callee.is_undefined())
    );
    vm.switch_realm_global(original);
    assert!(vm.in_loop_call_target(&program, callee).is_some());
}

#[test]
fn realm_lexical_state_follows_the_active_global_and_stays_rooted() {
    let mut vm = Vm::new(TestHost::default());
    let first_global = vm.object();
    let second_global = vm.object();
    vm.realm.globals = first_global;
    let first_binding = vm.intern_atom("firstRealmBinding");
    vm.realm.global_lexical_declarations.insert(first_binding);
    vm.realm
        .global_lexical_bindings
        .insert(first_binding, Value::number(1.0));

    assert_eq!(vm.switch_realm_global(second_global), first_global);
    assert!(
        !vm.realm
            .global_lexical_declarations
            .contains(&first_binding)
    );
    let second_binding = vm.intern_atom("secondRealmBinding");
    vm.realm.global_lexical_declarations.insert(second_binding);
    vm.realm
        .global_lexical_bindings
        .insert(second_binding, Value::number(2.0));

    let program = Engine::specialize("print(0);", "realm-switch.js").unwrap();
    vm.collect_now(&program);
    assert!(vm.heap.is_live(first_global));
    assert!(vm.heap.is_live(second_global));

    assert_eq!(vm.switch_realm_global(first_global), second_global);
    assert!(
        vm.realm
            .global_lexical_declarations
            .contains(&first_binding)
    );
    assert_eq!(
        vm.realm.global_lexical_bindings.get(&first_binding),
        Some(&Value::number(1.0))
    );
    assert!(
        !vm.realm
            .global_lexical_declarations
            .contains(&second_binding)
    );

    vm.switch_realm_global(second_global);
    assert!(
        vm.realm
            .global_lexical_declarations
            .contains(&second_binding)
    );
    assert_eq!(
        vm.realm.global_lexical_bindings.get(&second_binding),
        Some(&Value::number(2.0))
    );
}

#[test]
fn realm_intrinsic_registries_keep_each_realm_rooted() {
    let mut vm = Vm::new(TestHost::default());
    let first_global = vm.object();
    let second_global = vm.object();
    let first_error_prototype = vm.object();
    let second_error_prototype = vm.object();
    let first_iterator_prototype = vm.object();
    let second_iterator_prototype = vm.object();
    let first_regexp_constructor = vm.object();
    let first_regexp_prototype = vm.object();
    let second_regexp_constructor = vm.object();
    let second_regexp_prototype = vm.object();
    let first_segmenter_prototype = vm.object();
    let second_segmenter_prototype = vm.object();
    vm.realm
        .intrinsics
        .builtin_prototypes
        .insert((first_global, Native::TypeError), first_error_prototype);
    vm.realm
        .intrinsics
        .builtin_prototypes
        .insert((second_global, Native::TypeError), second_error_prototype);
    vm.realm.intrinsics.iterator_prototypes.insert(
        first_global,
        IteratorRealmPrototypes {
            helper: first_iterator_prototype,
            wrapper: first_iterator_prototype,
            generator: first_iterator_prototype,
            async_generator: first_iterator_prototype,
        },
    );
    vm.realm.intrinsics.regexp_intrinsics.insert(
        first_global,
        RegExpIntrinsics::new(first_regexp_constructor, first_regexp_prototype),
    );
    vm.realm.intrinsics.regexp_intrinsics.insert(
        second_global,
        RegExpIntrinsics::new(second_regexp_constructor, second_regexp_prototype),
    );
    vm.realm
        .intrinsics
        .intl_segmenter_prototypes
        .insert(first_global, first_segmenter_prototype);
    vm.realm
        .intrinsics
        .intl_segmenter_prototypes
        .insert(second_global, second_segmenter_prototype);
    vm.realm.intrinsics.iterator_prototypes.insert(
        second_global,
        IteratorRealmPrototypes {
            helper: second_iterator_prototype,
            wrapper: second_iterator_prototype,
            generator: second_iterator_prototype,
            async_generator: second_iterator_prototype,
        },
    );

    let program = Engine::specialize("print(0);", "realm-intrinsics.js").unwrap();
    vm.collect_now(&program);

    for object in [
        first_global,
        second_global,
        first_error_prototype,
        second_error_prototype,
        first_iterator_prototype,
        second_iterator_prototype,
        first_regexp_constructor,
        first_regexp_prototype,
        second_regexp_constructor,
        second_regexp_prototype,
        first_segmenter_prototype,
        second_segmenter_prototype,
    ] {
        assert!(vm.heap.is_live(object));
    }
    assert_eq!(
        vm.realm
            .intrinsics
            .builtin_prototypes
            .get(&(first_global, Native::TypeError)),
        Some(&first_error_prototype)
    );
    assert_eq!(
        vm.realm
            .intrinsics
            .builtin_prototypes
            .get(&(second_global, Native::TypeError)),
        Some(&second_error_prototype)
    );
    assert_eq!(
        vm.realm
            .intrinsics
            .iterator_prototypes
            .get(&first_global)
            .map(|prototypes| prototypes.generator),
        Some(first_iterator_prototype)
    );
    assert_eq!(
        vm.realm
            .intrinsics
            .iterator_prototypes
            .get(&second_global)
            .map(|prototypes| prototypes.generator),
        Some(second_iterator_prototype)
    );
    assert_eq!(
        vm.realm
            .intrinsics
            .regexp_intrinsics
            .get(&first_global)
            .map(|intrinsics| (intrinsics.constructor, intrinsics.prototype)),
        Some((first_regexp_constructor, first_regexp_prototype))
    );
    assert_eq!(
        vm.realm
            .intrinsics
            .regexp_intrinsics
            .get(&second_global)
            .map(|intrinsics| (intrinsics.constructor, intrinsics.prototype)),
        Some((second_regexp_constructor, second_regexp_prototype))
    );
    assert_eq!(
        vm.realm
            .intrinsics
            .intl_segmenter_prototypes
            .get(&first_global),
        Some(&first_segmenter_prototype)
    );
    assert_eq!(
        vm.realm
            .intrinsics
            .intl_segmenter_prototypes
            .get(&second_global),
        Some(&second_segmenter_prototype)
    );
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
fn function_native_info_lookup_transitions_match_in_both_execution_modes() {
    let source = r#"
Error.prepareStackTrace=(_,frames)=>frames;
const changes={name:f=>f.name,length:f=>f.length,reflect:f=>Reflect.get(f,'name'),computed:(f,k)=>f[k]};
for(const [kind,read] of Object.entries(changes)) {
 const fn=Function('return new Error().stack[0]');Object.setPrototypeOf({},fn);
 if(fn().getFunctionName()!=='anonymous')throw Error('setup '+kind);
 read(fn,'name');const expected=kind==='name'||kind==='length'?'eval':'anonymous';
 if(fn().getFunctionName()!==expected)throw Error('lookup '+kind);
}
const fn=Function('return new Error().stack[0]');delete fn.length;Object.setPrototypeOf({},fn);void fn.name;
if(fn().getFunctionName()!=='anonymous')throw Error('deleted length layout');
"#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "function-info-lookup.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "function-info-lookup.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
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
