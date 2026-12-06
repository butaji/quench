//! VM regressions: definition record roots.

use super::super::object_descriptors::PropertyDescriptorRecord;
use super::*;
use quench_runtime::{Diagnostic, ResidualProgram};

type CompileFn = fn(&str, &str) -> Result<ResidualProgram, Vec<Diagnostic>>;

/// The values of the named globals of `vm`, in the order given.
fn global_values<const N: usize>(vm: &mut Vm, names: [&str; N]) -> [Value; N] {
    names.map(|name| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.core.realm.globals, atom).unwrap()
    })
}

fn legacy_accessor_source(phase: &str) -> String {
    format!(
        r#"
                    var marker = {{kind:'{phase}'}};
                    var target = '{phase}' === 'boxed' ? 1 : {{}};
                    if ('{phase}'.startsWith('proxy-')) target = new Proxy(target, {{defineProperty() {{
                        $262.gc(); if ('{phase}' === 'proxy-throw') throw marker; return false;
                    }}}});
                    var key = {{toString() {{$262.gc(); if ('{phase}' === 'key-throw') throw marker; return 'entry';}}}};
                    var makeAccessor = function() {{return function() {{return 42;}};}};
                "#
    )
}

fn assert_legacy_accessor_outcome(
    vm: &mut Vm,
    program: &ResidualProgram,
    phase: &str,
    result: Result<Value, JsError>,
    marker: Value,
) {
    match phase {
        "success" | "boxed" => assert_eq!(result.unwrap(), Value::UNDEFINED),
        "invalid" | "proxy-reject" => {
            let error = result.unwrap_err();
            assert!(vm.format_error(program, &error).contains("TypeError"));
        }
        _ => assert_eq!(result.unwrap_err().thrown_value(), Some(marker)),
    }
}

fn check_legacy_accessor_phase(compile: CompileFn, native: Native, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let program = compile(
        &legacy_accessor_source(phase),
        "legacy-accessor-record-roots.js",
    )
    .unwrap();
    vm.execute(&program).unwrap();
    let values = global_values(&mut vm, ["target", "key", "marker", "makeAccessor"]);
    let accessor = vm
        .call_value(&program, values[3], Value::UNDEFINED, &[])
        .unwrap();
    let weak = vm.core.heap.weak_handle(accessor).unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let argument = if phase == "invalid" {
        Value::UNDEFINED
    } else {
        accessor
    };
    let result =
        vm.object_prototype_define_accessor(&program, native, values[0], &[values[1], argument]);
    assert_legacy_accessor_outcome(&mut vm, &program, phase, result, values[2]);
    assert_eq!(vm.core.heap.root_count_for_test(), roots, "{phase}");
    assert_eq!(vm.call_stack.active_call_roots.len(), calls, "{phase}");
    vm.collect_now(&program);
    assert_eq!(
        vm.core.heap.weak_value(weak).is_some(),
        phase == "success",
        "{phase}"
    );
}

#[test]
fn legacy_accessor_record_roots_release_after_each_completion() {
    for compile in [
        Engine::specialize as CompileFn,
        Engine::specialize_unspecialized,
    ] {
        for native in [
            Native::ObjectPrototypeDefineGetter,
            Native::ObjectPrototypeDefineSetter,
        ] {
            for phase in [
                "success",
                "boxed",
                "key-throw",
                "invalid",
                "proxy-reject",
                "proxy-throw",
            ] {
                check_legacy_accessor_phase(compile, native, phase);
            }
        }
    }
}

fn class_field_source(phase: &str) -> String {
    format!(
        r#"
                var target = {{}}, marker = {{kind:'{phase}'}}, symbol = Symbol('entry');
                if ('{phase}' === 'reject') Object.preventExtensions(target);
                if ('{phase}'.startsWith('proxy-')) target = new Proxy(target, {{defineProperty() {{
                    $262.gc(); if ('{phase}' === 'proxy-throw') throw marker; return false;
                }}}});
                var makeValue = function() {{return {{rank:42}};}};
            "#
    )
}

fn assert_class_field_outcome(
    vm: &mut Vm,
    program: &ResidualProgram,
    phase: &str,
    result: Result<(), JsError>,
    marker: Value,
) {
    match phase {
        "ordinary" | "symbol" => result.unwrap(),
        "proxy-throw" => assert_eq!(result.unwrap_err().thrown_value(), Some(marker)),
        "private" => assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("private names are not public class-field keys")
        ),
        _ => {
            let error = result.unwrap_err();
            assert!(vm.format_error(program, &error).contains("TypeError"));
        }
    }
}

fn check_class_field_phase(compile: CompileFn, phase: &str) {
    use super::super::property_key::PropertyKey;
    let mut vm = Vm::new(TestHost::default().with_test262());
    let program = compile(&class_field_source(phase), "class-field-record-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let values = global_values(&mut vm, ["target", "marker", "symbol", "makeValue"]);
    let atom = vm.intern_atom("entry");
    let key = match phase {
        "symbol" => PropertyKey::symbol(values[2]),
        "private" => PropertyKey::private(values[1], atom),
        _ => PropertyKey::string(atom),
    };
    let value = vm
        .call_value(&program, values[3], Value::UNDEFINED, &[])
        .unwrap();
    let weak = vm.core.heap.weak_handle(value).unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.define_class_field(&program, values[0], key, value);
    assert_class_field_outcome(&mut vm, &program, phase, result, values[1]);
    assert_eq!(vm.core.heap.root_count_for_test(), roots, "{phase}");
    assert_eq!(vm.call_stack.active_call_roots.len(), calls, "{phase}");
    vm.collect_now(&program);
    assert_eq!(
        vm.core.heap.weak_value(weak).is_some(),
        matches!(phase, "ordinary" | "symbol"),
        "{phase}"
    );
}

#[test]
fn class_field_record_roots_release_after_each_completion() {
    for compile in [
        Engine::specialize as CompileFn,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "ordinary",
            "symbol",
            "private",
            "reject",
            "proxy-reject",
            "proxy-throw",
        ] {
            check_class_field_phase(compile, phase);
        }
    }
}

fn descriptor_source(phase: &str) -> String {
    format!(
        r#"
                var descriptor = '{phase}' === 'data-success' || '{phase}' === 'writable-throw' || '{phase}' === 'mixed'
                    ? {{get value() {{$262.gc(); return {{rank:42}};}},
                        get writable() {{$262.gc(); if ('{phase}' === 'writable-throw') throw {{kind:'{phase}'}}; return true;}}}}
                    : {{}};
                if ('{phase}' !== 'data-success' && '{phase}' !== 'writable-throw') {{
                    Object.defineProperty(descriptor, 'get', {{get() {{$262.gc();
                        if ('{phase}' === 'get-throw') throw {{kind:'{phase}'}};
                        if ('{phase}' === 'invalid-get') return 1;
                        return function() {{return 42;}};
                    }}}});
                    Object.defineProperty(descriptor, 'set', {{get() {{$262.gc();
                        if ('{phase}' === 'set-throw') throw {{kind:'{phase}'}};
                        if ('{phase}' === 'invalid-set') return 1;
                        return function(value) {{this.saved = value;}};
                    }}}});
                }}
            "#
    )
}

fn assert_descriptor_error(vm: &mut Vm, program: &ResidualProgram, phase: &str, error: &JsError) {
    if phase.ends_with("-throw") {
        let thrown = error.thrown_value().unwrap();
        let atom = vm.intern_atom("kind");
        let kind = vm.own_property(thrown, atom).unwrap();
        assert_eq!(vm.to_string(program, kind).unwrap(), phase);
    } else {
        assert!(vm.format_error(program, error).contains("TypeError"));
    }
}

fn assert_descriptor_record(
    vm: &mut Vm,
    program: &ResidualProgram,
    phase: &str,
    record: PropertyDescriptorRecord,
    roots: usize,
) {
    let value = if phase == "data-success" {
        let value = record.value.unwrap();
        let atom = vm.intern_atom("rank");
        assert_eq!(vm.own_property(value, atom), Some(Value::number(42.0)));
        value
    } else {
        let getter = record.getter.unwrap();
        assert_eq!(
            vm.call_value(program, getter, Value::UNDEFINED, &[])
                .unwrap(),
            Value::number(42.0)
        );
        getter
    };
    let weak = vm.core.heap.weak_handle(value).unwrap();
    let projection = vm.from_property_descriptor(record).unwrap();
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    let projection = vm.core.heap.weak_handle(projection).unwrap();
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(weak).is_none());
    assert!(vm.core.heap.weak_value(projection).is_none());
}

fn check_descriptor_phase(compile: CompileFn, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let program = compile(&descriptor_source(phase), "descriptor-record-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let atom = vm.intern_atom("descriptor");
    let descriptor = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = vm.to_property_descriptor(&program, descriptor);
    assert_eq!(result.is_ok(), phase.ends_with("success"), "{phase}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    match result {
        Err(error) => assert_descriptor_error(&mut vm, &program, phase, &error),
        Ok(record) => assert_descriptor_record(&mut vm, &program, phase, record, roots),
    }
}

#[test]
fn descriptor_record_roots_release_after_field_completion() {
    for compile in [
        Engine::specialize as CompileFn,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "data-success",
            "accessor-success",
            "writable-throw",
            "get-throw",
            "set-throw",
            "invalid-get",
            "invalid-set",
            "mixed",
        ] {
            check_descriptor_phase(compile, phase);
        }
    }
}

/// The `source` text of `lane_in_place_steps_keep_property_definition_records`.
const LANE_IN_PLACE_STEPS_KEEP_PROPERTY_DEFINITION_RECORDS_SOURCE: &str = r#"
      const out = [];
      function desc(o, key) {
        const d = Object.getOwnPropertyDescriptor(o, key);
        if (!d) return "none";
        const value = typeof d.value === "function" ? d.value() : String(d.value);
        return [value, d.writable, d.enumerable, d.configurable, typeof d.get, typeof d.set].map(String).join("/");
      }
      function run(round) {
        const log = [];
        const key = { toString() { log.push("key" + round); return "computed" + round; } };
        const literal = {
          method() { return "lm"; },
          get accessor() { return "lg"; },
          set accessor(v) { log.push("lset" + v); },
          [key]() { return "lk"; },
          get ["ga" + round]() { return 41 + round; },
        };
        literal.accessor = 3;
        const symbol = Symbol("s" + round);
        class C {
          #hidden() { return "h"; }
          method() { return "cm"; }
          static staticMethod() { return "cs"; }
          get accessor() { return "cg"; }
          set accessor(v) { log.push("cset" + v); }
          static get staticAccessor() { return 7; }
          static set staticAccessor(v) { log.push("sset" + v); }
          [key]() { return "ck"; }
          [symbol]() { return "sk"; }
          read() { return this.#hidden(); }
        }
        const c = new C(); c.accessor = 4; C.staticAccessor = 5;
        out.push(round,
          desc(literal, "method"), desc(literal, "accessor"), desc(literal, "computed" + round), desc(literal, "ga" + round),
          desc(C.prototype, "method"), desc(C.prototype, "accessor"), desc(C.prototype, "computed" + round),
          desc(C, "staticMethod"), desc(C, "staticAccessor"),
          literal.method(), literal["computed" + round](), literal["ga" + round],
          c.method(), c["computed" + round](), c[symbol](), c.read(), C.staticMethod(), C.staticAccessor,
          Object.keys(literal).join("+"), Object.keys(C.prototype).join("+"), Object.keys(C).join("+"),
          log.join(","));
        const boom = { toString() { throw new RangeError("key"); } };
        for (const thunk of [() => ({ [boom]: 1 }), () => ({ get [boom]() {} }), () => class { [boom]() {} }, () => class { static [boom]() {} }]) {
          try { thunk(); out.push("ok"); } catch (e) { out.push(e.constructor.name + ":" + e.message); }
        }
      }
      for (let round = 0; round < 3; round++) run(round);
      print(out.join("|"));
    "#;

#[test]
fn lane_in_place_steps_keep_property_definition_records() {
    // Class methods and accessors and object-literal accessors define their descriptors in
    // place; computed keys coerce in source order, setters and private methods stay exact, a
    // throwing key conversion raises there, and repeated definitions keep their attributes.
    let source = LANE_IN_PLACE_STEPS_KEEP_PROPERTY_DEFINITION_RECORDS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-property-records.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "0|lm/true/true/true/undefined/undefined|undefined/undefined/true/true/function/function|lk/true/true/true/undefined/undefined|undefined/undefined/true/true/function/undefined|cm/true/false/true/undefined/undefined|undefined/undefined/false/true/function/function|ck/true/false/true/undefined/undefined|cs/true/false/true/undefined/undefined|undefined/undefined/false/true/function/function|lm|lk|41|cm|ck|sk|h|cs|7|method+accessor+computed0+ga0|||key0,lset3,key0,cset4,sset5|RangeError:key|RangeError:key|RangeError:key|RangeError:key|1|lm/true/true/true/undefined/undefined|undefined/undefined/true/true/function/function|lk/true/true/true/undefined/undefined|undefined/undefined/true/true/function/undefined|cm/true/false/true/undefined/undefined|undefined/undefined/false/true/function/function|ck/true/false/true/undefined/undefined|cs/true/false/true/undefined/undefined|undefined/undefined/false/true/function/function|lm|lk|42|cm|ck|sk|h|cs|7|method+accessor+computed1+ga1|||key1,lset3,key1,cset4,sset5|RangeError:key|RangeError:key|RangeError:key|RangeError:key|2|lm/true/true/true/undefined/undefined|undefined/undefined/true/true/function/function|lk/true/true/true/undefined/undefined|undefined/undefined/true/true/function/undefined|cm/true/false/true/undefined/undefined|undefined/undefined/false/true/function/function|ck/true/false/true/undefined/undefined|cs/true/false/true/undefined/undefined|undefined/undefined/false/true/function/function|lm|lk|43|cm|ck|sk|h|cs|7|method+accessor+computed2+ga2|||key2,lset3,key2,cset4,sset5|RangeError:key|RangeError:key|RangeError:key|RangeError:key"
        ]
    );
}
