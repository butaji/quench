//! VM regressions: shape property transitions.

use super::*;

use super::super::property_key::PropertyKey;

// Profiled builds count interpreted work exactly and hold no hints to clear.
#[cfg(not(quench_profiled))]
#[test]
fn shape_compaction_clears_own_field_hints() {
    // Read, nested read and store sites warmed on one layout hold its shape id as their own-field hint. A full
    // collection that compacts the shape table renumbers ids, after which an old id can name
    // another layout, so the compaction clears every hint (`LaneView::invalidate_shape_bindings`).
    const SITES: usize = 64;
    for body in ["return o.a + 0;", "o.a = v; return v;", "return o.n.a + 0;"] {
        let reads: String = (0..SITES)
            .map(|k| format!("function read{k}(o, v) {{ {body} }}\n"))
            .collect();
        let calls: String = (0..SITES).map(|k| format!("read{k},")).collect();
        let source = compaction_source(reads, calls);
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = Engine::specialize(&source, "field-hints-compaction.js").unwrap();
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            [(50 * (0..SITES).sum::<usize>()).to_string()]
        );
        assert!(held_field_hints(&vm) >= SITES);
        let shapes = vm.shapes.len();
        vm.collect_now(&program);
        assert!(
            vm.shapes.len() < shapes,
            "the collection compacted the shape table"
        );
        assert_eq!(held_field_hints(&vm), 0);
        // Re-enter the same read sites with `a` in the second slot. A derived slot reader
        // must not keep using its pre-compaction first-slot position.
        let resume = vm.lookup_atom("resume").unwrap();
        let resume = vm.own_property(vm.realm.globals, resume).unwrap();
        assert_eq!(
            vm.call_value(&program, resume, Value::UNDEFINED, &[])
                .unwrap(),
            Value::integer((50 * (0..SITES).sum::<usize>()) as i32),
        );
    }
}

#[cfg(not(quench_profiled))]
fn held_field_hints(vm: &Vm) -> usize {
    vm.programs
        .views_in_lane(super::super::program_store::ProgramId::MAIN)
        .into_iter()
        .flatten()
        .filter_map(super::super::program_store::derived_lane_view)
        .map(|view| view.held_field_hints())
        .sum::<usize>()
}

fn compaction_source(reads: String, calls: String) -> String {
    let source = format!(
        r#"
          {reads}
          var sites = [{calls}], sum = 0;
          function T(a, b) {{ this.a = a; this.b = b; this.n = this; }}
          function drive(read, o, n, v) {{ var s = 0; for (var i = 0; i < n; i++) s += read(o, v); return s; }}
          function resume() {{
            var result = 0;
            for (var k = 0; k < sites.length; k++) {{ var r = {{ before: -1, a: k }}; r.n = r; result += drive(sites[k], r, 50, k); }}
            return result;
          }}
          for (var k = 0; k < sites.length; k++) sum += drive(sites[k], new T(k, -1), 50, k);
          // Layouts no object keeps, so the next full collection compacts the table.
          for (var k = 0; k < 20000; k++) {{ var o = {{}}; o['junk' + k] = k; }}
          print(String(sum));
        "#
    );
    source
}

#[test]
fn added_property_shapes_preserve_every_attribute_combination_after_table_growth() {
    const PROPERTY_COUNT: usize = 128;
    let program = Engine::specialize("", "data-attribute-transitions.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.initialize(&program).unwrap();
    vm.heap.retain_allocations_for_test();
    let mut recorded = Vec::new();
    for index in 0..PROPERTY_COUNT {
        let key = PropertyKey::string(vm.intern_atom(&format!("field{index}")));
        for writable in [false, true] {
            for enumerable in [false, true] {
                for configurable in [false, true] {
                    let attributes = data_attributes(writable, enumerable, configurable);
                    let object = vm.object();
                    create_data_property(&mut vm, object, key, Value::integer(1), attributes);
                    recorded.push((key, attributes, vm.object_data(object).unwrap().shape()));
                }
            }
        }
    }
    let shape_count = vm.shapes.len();
    for (key, attributes, shape) in recorded {
        let object = vm.object();
        create_data_property(&mut vm, object, key, Value::integer(2), attributes);
        assert_eq!(vm.object_data(object).unwrap().shape(), shape);
        assert!(vm.property_attributes(object, key) == Some(attributes));
    }
    assert_eq!(vm.shapes.len(), shape_count);
}

fn data_attributes(
    writable: bool,
    enumerable: bool,
    configurable: bool,
) -> super::super::PropertyAttributes {
    super::super::PropertyAttributes {
        writable,
        enumerable,
        configurable,
        accessor: false,
        getter: None,
        setter: None,
    }
}

fn create_data_property(
    vm: &mut Vm,
    object: Value,
    key: PropertyKey,
    value: Value,
    attributes: super::super::PropertyAttributes,
) {
    vm.create_shape_data_property(
        object,
        key,
        value,
        super::super::DataAttributes::of(attributes).unwrap(),
    )
    .unwrap();
}

#[test]
fn equivalent_data_descriptor_transitions_share_one_shape() {
    use super::super::property_key::PropertyKey;

    let program = Engine::specialize("", "descriptor-transition.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.initialize(&program).unwrap();
    vm.heap.retain_allocations_for_test();

    let atom = vm.intern_atom("field");
    let attributes = super::super::PropertyAttributes::READ_ONLY;
    let first = vm.object();
    vm.set_property(first, atom, Value::integer(1)).unwrap();
    vm.set_property_attributes(first, PropertyKey::string(atom), attributes);
    let first_shape = vm.object_data(first).unwrap().shape();
    let shape_count = vm.shapes.len();

    let second = vm.object();
    vm.set_property(second, atom, Value::integer(2)).unwrap();
    vm.set_property_attributes(second, PropertyKey::string(atom), attributes);

    assert_eq!(vm.object_data(second).unwrap().shape(), first_shape);
    assert_eq!(vm.shapes.len(), shape_count);
}

#[test]
fn new_accessor_properties_reach_the_two_step_shape_in_one_add() {
    let program = Engine::specialize("", "accessor-add.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.initialize(&program).unwrap();
    vm.heap.retain_allocations_for_test();

    let key = super::super::property_key::PropertyKey::string(vm.intern_atom("binding"));
    let accessor = |getter, setter| super::super::PropertyAttributes {
        writable: false,
        enumerable: true,
        configurable: false,
        accessor: true,
        getter: Some(getter),
        setter,
    };
    let (first_getter, second_getter, setter) = (vm.object(), vm.object(), vm.object());
    let two_step = vm.object();
    vm.set_shape_property(two_step, key, Value::UNDEFINED)
        .unwrap();
    vm.set_property_attributes(two_step, key, accessor(first_getter, None));
    let fused = vm.object();
    vm.create_shape_accessor_property(fused, key, accessor(second_getter, None))
        .unwrap();

    assert_eq!(
        vm.object_data(fused).unwrap().shape(),
        vm.object_data(two_step).unwrap().shape()
    );
    assert!(vm.property_attributes(fused, key) == Some(accessor(second_getter, None)));
    assert!(vm.property_attributes(two_step, key) == Some(accessor(first_getter, None)));

    let both = vm.object();
    vm.create_shape_accessor_property(both, key, accessor(first_getter, Some(setter)))
        .unwrap();
    assert!(vm.property_attributes(both, key) == Some(accessor(first_getter, Some(setter))));
}

#[test]
fn accessor_descriptor_transitions_do_not_root_values_in_the_cache() {
    let program = Engine::specialize("", "accessor-transition.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.initialize(&program).unwrap();
    vm.heap.retain_allocations_for_test();

    let atom = vm.intern_atom("field");
    let first_getter = vm.native_value(Native::Object);
    let second_getter = vm.native_value(Native::Array);
    let setter = vm.native_value(Native::Function);
    // A lone getter, or a getter with a setter as one pair cell, lives in its object's slot,
    // so the two objects share one shape.
    for (setter, shared) in [(None, true), (Some(setter), true)] {
        let first = vm.object();
        let second = vm.object();
        for (object, getter) in [(first, first_getter), (second, second_getter)] {
            define_accessor(&mut vm, object, atom, getter, setter);
        }

        let (first_attributes, second_attributes) =
            accessor_pair_attributes(&vm, first, second, atom);
        assert_eq!(first_attributes.getter, Some(first_getter));
        assert_eq!(second_attributes.getter, Some(second_getter));
        assert_eq!(
            (first_attributes.setter, second_attributes.setter),
            (setter, setter)
        );
        assert_eq!(
            vm.object_data(first).unwrap().shape() == vm.object_data(second).unwrap().shape(),
            shared
        );
    }
}

fn define_accessor(
    vm: &mut Vm,
    object: Value,
    atom: quench_runtime::bytecode::Atom,
    getter: Value,
    setter: Option<Value>,
) {
    vm.set_property(object, atom, Value::UNDEFINED).unwrap();
    vm.set_property_attributes(
        object,
        PropertyKey::string(atom),
        super::super::PropertyAttributes {
            writable: false,
            enumerable: false,
            configurable: true,
            accessor: true,
            getter: Some(getter),
            setter,
        },
    );
}

fn accessor_pair_attributes(
    vm: &Vm,
    first: Value,
    second: Value,
    atom: quench_runtime::bytecode::Atom,
) -> (
    super::super::PropertyAttributes,
    super::super::PropertyAttributes,
) {
    let first_attributes = vm
        .property_attributes(first, PropertyKey::string(atom))
        .unwrap();
    let second_attributes = vm
        .property_attributes(second, PropertyKey::string(atom))
        .unwrap();
    (first_attributes, second_attributes)
}

/// The `source` text of `accessor_descriptors_share_get_and_set_property_semantics`.
const ACCESSOR_DESCRIPTORS_SHARE_GET_AND_SET_PROPERTY_SEMANTICS_SOURCE: &str = r#"
      var object = {};
      Object.defineProperty(object, "value", {
        get: function() { return 3; },
        set: function(next) { print(next); }
      });
      print(object.value);
      object.value = 9;
      var descriptor = Object.getOwnPropertyDescriptor(object, "value");
      print(typeof descriptor.get);
      print(typeof descriptor.set);
      var prototype = {};
      var receiver = Object.create(prototype);
      Object.defineProperty(prototype, "inherited", {
        get: function() { return this === receiver ? 7 : 0; },
        set: function(next) { print(this === receiver); }
      });
      print(receiver.inherited);
      receiver.inherited = 11;
      var lockedPrototype = {};
      Object.defineProperty(lockedPrototype, "locked", { value: 1, writable: false });
      var lockedReceiver = Object.create(lockedPrototype);
      try { lockedReceiver.locked = 2; print("not-blocked"); }
      catch (error) { print("blocked"); }
      print(lockedReceiver.locked);
      print(Object.hasOwn(lockedReceiver, "locked"));
      class Accessor {
        constructor(value) { this._value = value; }
        get value() { return this._value; }
        set value(next) { this._value = next; }
        static get kind() { return "class"; }
      }
      var instance = new Accessor(4);
      print(instance.value);
      instance.value = 6;
      print(instance.value);
      print(Accessor.kind);
    "#;

#[test]
fn accessor_descriptors_share_get_and_set_property_semantics() {
    let source = ACCESSOR_DESCRIPTORS_SHARE_GET_AND_SET_PROPERTY_SEMANTICS_SOURCE;
    for strict in [false, true] {
        let source = if strict {
            format!("'use strict';\n{source}")
        } else {
            source.to_owned()
        };
        for compile in [Engine::specialize, Engine::specialize_unspecialized] {
            let program = compile(&source, "accessor.js").unwrap();
            let output = Rc::new(RefCell::new(Vec::new()));
            let mut vm = Vm::new(TestHost::writing_to(output.clone()));
            vm.execute(&program).unwrap();
            assert_eq!(
                output.borrow().as_slice(),
                [
                    "3",
                    "9",
                    "function",
                    "function",
                    "7",
                    "true",
                    if strict { "blocked" } else { "not-blocked" },
                    "1",
                    "false",
                    "4",
                    "6",
                    "class"
                ],
                "strict={strict}"
            );
        }
    }
}

#[test]
fn data_and_accessor_slots_follow_wide_dictionary_edits() {
    let source = r#"
        class Cell {
            #id = 17;
            read() { return this.#id; }
        }
        for (const target of [new Cell(), new Cell(), {}, [], function () {}]) {
            for (let i = 0; i < 96; i++) target["k" + i] = i;
            for (let i = 0; i < 80; i++) delete target["k" + i];
            const sym = Symbol("key");
            target[sym] = 40;
            Object.defineProperty(target, "a", { get() { return this[sym] + 2; },
                set(x) { this[sym] = x; }, enumerable: true });
            target.b = 99;
            target.a = 7;
            console.log(target.k80, target.k95, target.a, target.b,
                target instanceof Cell ? target.read() : 0, Object.keys(target).slice(-2).join(","));
        }
    "#;
    assert_eq!(
        printed(source, "shape.js"),
        [
            "80 95 9 99 17 a,b",
            "80 95 9 99 17 a,b",
            "80 95 9 99 0 a,b",
            "80 95 9 99 0 a,b",
            "80 95 9 99 0 a,b",
        ]
    );
}
