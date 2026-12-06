//! VM regressions: typed array roots.

use super::*;

#[test]
fn typed_array_index_stores_convert_and_ignore_out_of_range_indices() {
    // Integer-indexed stores go straight to TypedArraySetElement: values convert by kind,
    // out-of-range indices and prototype setters are never reached, and a non-typed
    // receiver inheriting from a typed array gets an ordinary own property.
    let source = "var u = new Uint8Array(4), c = new Uint8ClampedArray(1), seen = 0;\n\
         Object.defineProperty(Object.getPrototypeOf(Uint8Array.prototype), 5, { set: function () { seen++; }, configurable: true });\n\
         u[0] = 300; u[1] = -1; u[2] = { valueOf: function () { return 7; } }; u[5] = 1; c[0] = 300;\n\
         var o = Object.create(u); o[0] = 42;\n\
         delete Object.getPrototypeOf(Uint8Array.prototype)[5];\n\
         var result = [Array.from(u).join(), c[0], seen, u[5], u[0], Object.keys(o).join()].join('|');";
    assert_eq!(global_text(source, "result"), "44,255,7,0|255|0||44|0");
}

#[test]
fn typed_initialization_roots_release_after_iterator_and_conversion_errors() {
    let sources = [
        ("({length: Number.MAX_SAFE_INTEGER + 1})", true),
        (
            "({length: 2, 0: {valueOf() {$262.gc(); return '7'}}, 1: '8'})",
            false,
        ),
        (
            "({length: 2, 0: {valueOf() {$262.gc(); throw new Error('convert')}}, 1: '8'})",
            true,
        ),
        (
            "({[Symbol.iterator]() {let index = 0; return {get next() {$262.gc(); return function() {return index++ ? {done: true} : {value: {valueOf() {$262.gc(); return '7'}}, done: false}}}}}})",
            false,
        ),
        (
            "({[Symbol.iterator]() {return {next() {$262.gc(); throw new Error('next')}}}})",
            true,
        ),
        (
            "({[Symbol.iterator]() {return {next() {return {get done() {$262.gc(); throw new Error('done')}}}}}})",
            true,
        ),
        (
            "({[Symbol.iterator]() {return {next() {return {done: false, get value() {$262.gc(); throw new Error('value')}}}}}})",
            true,
        ),
        (
            "({[Symbol.iterator]() {let index = 0; return {next() {return index++ ? {done: true} : {value: {valueOf() {$262.gc(); throw new Error('convert')}}, done: false}}}}})",
            true,
        ),
    ];
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (name, kind) in [
            ("Uint8Array", TypedArrayKind::Uint8),
            ("BigInt64Array", TypedArrayKind::BigInt64),
            ("BigUint64Array", TypedArrayKind::BigUint64),
        ] {
            for (source, fails) in sources {
                for from in [false, true] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let program = compile(
                        &format!("var source = {source};"),
                        "typed-initialization-roots.js",
                    )
                    .unwrap();
                    vm.execute(&program).unwrap();
                    let atom = vm.intern_atom("source");
                    let source = vm.own_property(vm.realm.globals, atom).unwrap();
                    let atom = vm.intern_atom(name);
                    let constructor = vm.own_property(vm.realm.globals, atom).unwrap();
                    let roots = vm.heap.root_count_for_test();
                    let outcome = if from {
                        vm.array_modern_native(
                            &program,
                            Native::TypedArrayFrom,
                            constructor,
                            &[source],
                        )
                    } else {
                        vm.construct_typed_array_native(&program, &[source], kind, name)
                    };
                    assert_eq!(outcome.is_err(), fails, "{name}, from={from}, {source:?}");
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    if let Ok(result) = outcome {
                        let handle = vm.heap.weak_handle(result).unwrap();
                        vm.collect_now(&program);
                        assert!(vm.heap.weak_value(handle).is_none());
                    }
                }
            }
        }
    }
}

#[test]
fn typed_fill_and_assignment_roots_release_after_coercion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for constructor in ["Uint8Array", "BigInt64Array", "BigUint64Array"] {
            let element = if constructor == "Uint8Array" {
                "7"
            } else {
                "7n"
            };
            for (setup, fails) in [
                (format!("var value = {element}; var start = 0; var end = undefined;"), false),
                ("var value = {valueOf() {$262.gc(); throw new Error('value')}}; var start = 0; var end = undefined;".into(), true),
                (format!("var value = {element}; var start = {{valueOf() {{$262.gc(); throw new Error('start')}}}}; var end = undefined;"), true),
                (format!("var value = {element}; var start = 0; var end = {{valueOf() {{$262.gc(); throw new Error('end')}}}};"), true),
                (format!("var value = {element}; var start = {{valueOf() {{$262.detachArrayBuffer(source.buffer); $262.gc(); return 0}}}}; var end = undefined;"), true),
                (format!("var value = {element}; var start = 0; var end = {{valueOf() {{$262.detachArrayBuffer(source.buffer); $262.gc(); return 1}}}};"), true),
            ] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let program = compile(&format!("var source = new {constructor}(3); {setup}"), "typed-fill-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let mut values = Vec::new();
                for name in ["source", "value", "start", "end"] {
                    let atom = vm.intern_atom(name);
                    values.push(vm.own_property(vm.realm.globals, atom).unwrap());
                }
                let roots = vm.heap.root_count_for_test();
                let result = vm.typed_array_native(&program, Native::Uint8ArrayFill, values[0], &values[1..]);
                assert_eq!(result.is_err(), fails, "{constructor}: {setup}");
                assert_eq!(vm.heap.root_count_for_test(), roots);
            }
            for fails in [false, true] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let coercion = if fails {
                    "throw new Error('value')".to_owned()
                } else {
                    format!("return {element}")
                };
                let program = compile(&format!("var source = new {constructor}(1); var value = {{valueOf() {{$262.gc(); {coercion}}}}};"), "typed-set-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let source_atom = vm.intern_atom("source");
                let source = vm.own_property(vm.realm.globals, source_atom).unwrap();
                let value_atom = vm.intern_atom("value");
                let value = vm.own_property(vm.realm.globals, value_atom).unwrap();
                let roots = vm.heap.root_count_for_test();
                let result = vm.typed_array_set(&program, source, 0, value);
                assert_eq!(result.is_err(), fails);
                assert_eq!(vm.heap.root_count_for_test(), roots);
            }
        }
    }
}

#[test]
fn typed_sort_snapshot_roots_release_after_comparator_errors() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for constructor in ["Uint8Array", "BigInt64Array", "BigUint64Array"] {
            for (comparator, fails) in [
                ("undefined", false),
                (
                    "(left, right) => left < right ? -1 : left > right ? 1 : 0",
                    false,
                ),
                ("() => {throw new Error('compare')}", true),
                ("() => ({valueOf() {throw new Error('coercion')}})", true),
            ] {
                for native in [
                    Native::TypedArraySort,
                    Native::TypedArrayToSorted,
                    Native::TypedArrayToReversed,
                ] {
                    let mut vm = Vm::new(TestHost::default());
                    let values = if constructor == "Uint8Array" {
                        "[3, 1, 2]"
                    } else {
                        "[3n, 1n, 2n]"
                    };
                    let source = format!(
                        "var source = new {constructor}({values}); var comparator = {comparator};"
                    );
                    let program = compile(&source, "typed-sort-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let source_atom = vm.intern_atom("source");
                    let source = vm.own_property(vm.realm.globals, source_atom).unwrap();
                    let comparator_atom = vm.intern_atom("comparator");
                    let comparator = vm.own_property(vm.realm.globals, comparator_atom).unwrap();
                    let roots_before = vm.heap.root_count_for_test();
                    let outcome = vm.typed_array_native(&program, native, source, &[comparator]);
                    assert_eq!(
                        outcome.is_err(),
                        fails && native != Native::TypedArrayToReversed
                    );
                    assert_eq!(vm.heap.root_count_for_test(), roots_before);
                    if native != Native::TypedArraySort
                        && let Ok(result) = outcome
                    {
                        let handle = vm.heap.weak_handle(result).unwrap();
                        vm.collect_now(&program);
                        assert!(vm.heap.weak_value(handle).is_none());
                    }
                }
            }
        }
    }
}

#[test]
fn completed_typed_array_iterators_release_source_and_backing() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for native in [
            Native::Uint8ArrayKeys,
            Native::Uint8ArrayValues,
            Native::Uint8ArrayEntries,
        ] {
            let mut vm = Vm::new(TestHost::default().with_test262());
            let program = compile(
                "function source() {return new Uint8Array([42]);}",
                "typed-iterator-release.js",
            )
            .unwrap();
            vm.execute(&program).unwrap();
            let atom = vm.intern_atom("source");
            let factory = vm.own_property(vm.realm.globals, atom).unwrap();
            let source = vm
                .call_value(&program, factory, Value::UNDEFINED, &[])
                .unwrap();
            let buffer = match vm.heap.get(source) {
                Some(super::super::Cell::TypedArray { buffer, .. }) => *buffer,
                _ => panic!("typed source"),
            };
            let iterator = vm.array_iterator_native(&program, native, source).unwrap();
            let handles = [iterator, source, buffer].map(|v| vm.heap.weak_handle(v).unwrap());
            let owner = vm.heap.root(iterator);
            vm.collect_now(&program);
            for (handle, value) in handles.iter().zip([iterator, source, buffer]) {
                assert_eq!(vm.heap.weak_value(*handle), Some(value));
            }
            vm.iterator_next(&program, iterator).unwrap();
            let result = vm.iterator_next(&program, iterator).unwrap();
            let atom = vm.intern_atom("done");
            assert_eq!(vm.own_property(result, atom), Some(Value::TRUE));
            vm.collect_now(&program);
            assert_eq!(vm.heap.weak_value(handles[0]), Some(iterator));
            assert!(vm.heap.weak_value(handles[1]).is_none());
            assert!(vm.heap.weak_value(handles[2]).is_none());
            let result = vm.iterator_next(&program, iterator).unwrap();
            assert_eq!(vm.own_property(result, atom), Some(Value::TRUE));
            vm.heap.release_root(owner);
            vm.collect_now(&program);
            assert!(vm.heap.weak_value(handles[0]).is_none());
        }
    }
}

#[test]
fn host_byte_views_preserve_intrinsics_backing_and_gc_edges() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let mut vm = Vm::new(TestHost::default());
        let program = compile("0;", "host-bytes.js").unwrap();
        vm.execute(&program).unwrap();
        for bytes in [vec![], vec![0, 127, 128, 255]] {
            let view = vm.embedding_uint8_array(&bytes).unwrap();
            let root = vm.heap.root(view);
            let prototype = match vm.heap.get(view) {
                Some(super::super::Cell::TypedArray { object, buffer, .. }) => {
                    assert_eq!(object.native.kind(), TypedArrayKind::Uint8);
                    assert!(matches!(
                        vm.heap.get(*buffer),
                        Some(super::super::Cell::ArrayBuffer {
                            shared: false,
                            detached: false,
                            resizable: false,
                            immutable: false,
                            ..
                        })
                    ));
                    object.proto()
                }
                _ => panic!("expected Uint8Array"),
            };
            assert_eq!(prototype, vm.typed_array_proto(TypedArrayKind::Uint8));
            vm.collect_now(&program);
            let view = vm.heap.root_value(root).unwrap();
            assert_eq!(vm.embedding_view_bytes(view).unwrap(), bytes);
            vm.heap.release_root(root);
        }
    }
}

#[test]
fn typed_array_getter_diagnostics_do_not_observe_guest_conversion_hooks() {
    let source = r#"
      let hooks=0;const object={toString(){hooks++;throw Error('guest hook');},[Symbol.toStringTag]:'Special'};
      for(const property of ['length','byteLength','byteOffset','buffer']) {
        const getter=Object.getOwnPropertyDescriptor(Object.getPrototypeOf(Uint8Array.prototype),property).get;
        const accessor={};Object.defineProperty(accessor,'toString',{get(){hooks++;throw Error('getter');}});
        const tagged={toString(){hooks++;throw Error('conversion');}};Object.defineProperty(tagged,Symbol.toStringTag,{get(){hooks++;throw Error('tag');}});
        for(const [value,label] of [[null,'null'],[undefined,'undefined'],[{},'#<Object>'],[object,'[object Special]'],[Object.create(Uint8Array.prototype),'[object Object]'],[Object.create(null),'[object Object]'],[accessor,'[object Object]'],[tagged,'[object Object]'],[new DataView(new ArrayBuffer(0)),'#<DataView>']]) {
          try { getter.call(value);throw Error('accepted invalid receiver'); }
          catch(error) { if(!(error instanceof TypeError)||error.message!==`Method get TypedArray.prototype.${property} called on incompatible receiver ${label}`)throw error; }
        }
      }
      if(hooks!==0)throw Error('diagnostics invoked guest conversion');
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "typed-getter-diagnostics.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "typed-getter-diagnostics.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

#[test]
fn nullish_property_diagnostics_include_original_property_names() {
    let source = r#"
      let hooks=0;const key={toString(){hooks++;throw Error('key hook');}};
      for(const value of [null,undefined]) {
        for(const property of ['length',1,Symbol('x')]) {
          try { value[property]; throw Error('accepted nullish receiver'); }
          catch(error) { if(!(error instanceof TypeError)||error.message!==`Cannot read properties of ${value} (reading '${String(property)}')`)throw error; }
        }
        try { value[key]; throw Error('accepted object key'); }
        catch(error) { if(!(error instanceof TypeError)||error.message!==`Cannot read properties of ${value}`)throw error; }
      }
      if(hooks!==0)throw Error('rejected base invoked key conversion');
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "nullish-property-errors.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "nullish-property-errors.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}

#[test]
fn typed_array_offset_and_content_errors_preserve_numeric_hooks_and_targets() {
    let source = r#"
const ab=new ArrayBuffer(5),calls=[];
try{new Uint8Array(ab,{valueOf(){calls.push('offset');return -1.5}},{valueOf(){calls.push('length');return 1}})}catch(e){print(e.name);print(e.message)}
print(calls.join());print(new Uint8Array(ab,-0.5).length);
const marker={};try{new Uint8Array(ab,{valueOf(){throw marker}})}catch(e){print(e===marker)}
for(const [target,source] of [[new Uint8Array(2),new BigInt64Array(1)],[new BigInt64Array(2),new Uint8Array(1)]]){
 try{target.set(source)}catch(e){print(e.name);print(e.message)}
 print(Array.from(target,String).join());
}
"#;
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "typed-array-offset-content-errors.js").unwrap();
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            [
                "RangeError",
                "Start offset -1.5 is outside the bounds of the buffer",
                "offset",
                "5",
                "true",
                "TypeError",
                "Cannot mix BigInt and other types, use explicit conversions",
                "0,0",
                "TypeError",
                "Cannot mix BigInt and other types, use explicit conversions",
                "0,0",
            ]
        );
    }
}

#[test]
fn typed_array_base_methods_validate_backing_before_arguments_with_node_diagnostics() {
    let source = r#"
      for(const name of ['includes','indexOf','join','reverse','fill','copyWithin','slice','keys','values','entries']) {
        for(const detached of [false,true]) {
          const buffer=new ArrayBuffer(8,{maxByteLength:16}),view=new Uint8Array(buffer,4,2);
          if(detached)buffer.transfer();else buffer.resize(2);
          let called=false;
          const argument={valueOf(){called=true;throw Error('argument coercion');},toString(){called=true;throw Error('argument coercion');}};
          try{Uint8Array.prototype[name].call(view,argument);throw Error('accepted invalid backing');}
          catch(error){
            const state=name==='keys'?'detached':'detached or out-of-bounds';
            if(!(error instanceof TypeError)||error.message!==`Cannot perform %TypedArray%.prototype.${name} on a ${state} ArrayBuffer`)throw error;
          }
          if(called)throw Error('converted argument before validating receiver');
        }
        const value={toString(){throw Error('public conversion');}};
        try{Uint8Array.prototype[name].call(value);throw Error('accepted invalid brand');}
        catch(error){
          const expected=name==='join'||name==='slice'?`Method %TypedArray%.prototype.${name} called on incompatible receiver [object Object]`:'this is not a typed array.';
          if(!(error instanceof TypeError)||error.message!==expected)throw error;
        }
      }
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "typed-method-diagnostics.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "typed-method-diagnostics.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}
