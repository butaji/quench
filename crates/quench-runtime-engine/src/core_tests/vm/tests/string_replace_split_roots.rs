//! VM regressions: string replace split roots.

use super::*;
use quench_runtime::heap::WeakHandle;
use quench_runtime::{Diagnostic, ResidualProgram};

/// An engine entry point under test: the specialized or the unspecialized compiler.
pub(super) type Compile = fn(&str, &str) -> Result<ResidualProgram, Vec<Diagnostic>>;

/// Calls the global factories `names`; each value stays rooted until all are made.
fn factory_results(vm: &mut Vm, program: &ResidualProgram, names: &[&str]) -> Vec<Value> {
    let mut values = Vec::new();
    let mut owners = Vec::new();
    for &name in names {
        let atom = vm.intern_atom(name);
        let factory = vm.own_property(vm.core.realm.globals, atom).unwrap();
        let value = vm
            .call_value(program, factory, Value::UNDEFINED, &[])
            .unwrap();
        values.push(value);
        owners.push(vm.core.heap.root(value));
    }
    for owner in owners {
        vm.core.heap.release_root(owner);
    }
    values
}

/// The weak handles of `values`, taken while they are alive.
fn weak_handles_of(vm: &Vm, values: &[Value]) -> Vec<WeakHandle> {
    values
        .iter()
        .map(|v| vm.core.heap.weak_handle(*v).unwrap())
        .collect()
}

/// Checks that a native call left the root and active call counts unchanged and every value alive.
fn assert_call_kept_roots(
    vm: &Vm,
    handles: &[WeakHandle],
    values: &[Value],
    roots: usize,
    calls: usize,
) {
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    for (handle, value) in handles.iter().zip(values) {
        assert_eq!(vm.core.heap.weak_value(*handle), Some(*value));
    }
}

/// Runs `check` on `value` after a collection, keeping `value` rooted meanwhile.
fn check_after_collection(
    vm: &mut Vm,
    program: &ResidualProgram,
    value: Value,
    check: impl FnOnce(&mut Vm),
) {
    let owner = vm.core.heap.root(value);
    vm.collect_now(program);
    check(vm);
    vm.core.heap.release_root(owner);
}

/// The `kind` of the value `error` threw: the name of the phase that threw it.
fn thrown_kind(vm: &mut Vm, program: &ResidualProgram, error: &JsError) -> String {
    let atom = vm.intern_atom("kind");
    let value = vm
        .own_property(error.thrown_value().unwrap(), atom)
        .unwrap();
    vm.to_string(program, value).unwrap()
}

/// After the call, every handle must be dead once the values are unreachable.
fn assert_handles_collected(vm: &mut Vm, program: &ResidualProgram, handles: Vec<WeakHandle>) {
    vm.collect_now(program);
    for handle in handles {
        assert!(vm.core.heap.weak_value(handle).is_none());
    }
}

/// The text `replace` must produce for the fallback case `kind`, with or without `all`.
fn fallback_replacement(all: bool, kind: &str) -> &'static str {
    match (all, kind) {
        (false, "empty") => "Xa-a",
        (true, "empty") => "XaX-XaX",
        (false, _) => "X-a",
        (true, _) => "X-X",
    }
}

#[test]
fn string_replace_protocol_roots_receiver_search_and_replacement() {
    for compile in [
        Engine::specialize as Compile,
        Engine::specialize_unspecialized,
    ] {
        for (all, phases) in [
            (false, &["method", "call"][..]),
            (
                true,
                &["is-regexp", "flags", "flags-string", "method", "call"][..],
            ),
        ] {
            for phase in phases {
                for abrupt in [false, true] {
                    replace_protocol_case(compile, all, phase, abrupt);
                }
            }
        }
    }
}

fn replace_protocol_case(compile: Compile, all: bool, phase: &str, abrupt: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = format!(
        r#"
                    function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function selected(){{return function(input,replacement){{hit('call');if(this.tag!==43||input.tag!==42||replacement.tag!==44)throw {{kind:'identity'}};return {{input:input,search:this,replacement:replacement}};}};}}
                    function receiver(){{return {{tag:42,[Symbol.toPrimitive](){{throw {{kind:'coerced'}};}}}};}}
                    function replacement(){{return {{tag:44,[Symbol.toPrimitive](){{throw {{kind:'coerced'}};}}}};}}
                    function search(){{return {{tag:43,get [Symbol.match](){{hit('is-regexp');return true;}},get flags(){{hit('flags');return {{[Symbol.toPrimitive](hint){{hit('flags-string');return 'g';}}}};}},get [Symbol.replace](){{hit('method');return selected();}}}};}}
                "#
    );
    let program = compile(&source, "string-replace-protocol-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let values = factory_results(&mut vm, &program, &["receiver", "search", "replacement"]);
    let handles = weak_handles_of(&vm, &values);
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let outcome = vm.string_replace_native(&program, values[0], &values[1..], all);
    assert_eq!(outcome.is_ok(), !abrupt, "{all}/{phase}/{abrupt}");
    assert_call_kept_roots(&vm, &handles, &values, roots, calls);
    match outcome {
        Ok(value) => check_after_collection(&mut vm, &program, value, |vm| {
            for (key, expected) in ["input", "search", "replacement"].iter().zip(&values) {
                let atom = vm.intern_atom(key);
                assert_eq!(vm.own_property(value, atom), Some(*expected));
            }
        }),
        Err(error) => assert_eq!(thrown_kind(&mut vm, &program, &error), phase),
    }
    assert_handles_collected(&mut vm, &program, handles);
}

#[test]
fn string_replace_fallback_roots_conversions_and_repeated_callback_input() {
    for compile in [
        Engine::specialize as Compile,
        Engine::specialize_unspecialized,
    ] {
        for all in [false, true] {
            for kind in ["template", "empty", "nonempty"] {
                let phases = if kind == "template" {
                    &["input", "search", "replacement"][..]
                } else if all {
                    &["input", "search", "call", "return-string", "second-call"][..]
                } else {
                    &["input", "search", "call", "return-string"][..]
                };
                for phase in phases {
                    for abrupt in [false, true] {
                        replace_fallback_case(compile, all, kind, phase, abrupt);
                    }
                }
            }
        }
    }
}

fn replace_fallback_case(compile: Compile, all: bool, kind: &str, phase: &str, abrupt: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = format!(
        r#"
                    function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function receiver(){{return {{[Symbol.toPrimitive](hint){{hit('input');if(hint!=='string')throw {{kind:'input-hint'}};return 'a-a';}}}};}}
                    function search(){{return {{[Symbol.match]:false,[Symbol.replace]:null,[Symbol.toPrimitive](hint){{hit('search');if(hint!=='string')throw {{kind:'search-hint'}};return '{kind}'==='empty'?'':'a';}}}};}}
                    function replacement(){{if('{kind}'==='template')return {{[Symbol.toPrimitive](hint){{hit('replacement');if(hint!=='string')throw {{kind:'replacement-hint'}};return 'X';}}}};
                        var calls=0;return function(matched,index,input){{hit('call');if(calls++===1)hit('second-call');if(input!=='a-a'||matched!==('{kind}'==='empty'?'':'a'))throw {{kind:'arguments'}};return {{[Symbol.toPrimitive](hint){{hit('return-string');if(hint!=='string')throw {{kind:'return-hint'}};return 'X';}}}};}};}}
                "#
    );
    let program = compile(&source, "string-replace-fallback-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let values = factory_results(&mut vm, &program, &["receiver", "search", "replacement"]);
    let handles = weak_handles_of(&vm, &values);
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let outcome = vm.string_replace_native(&program, values[0], &values[1..], all);
    assert_eq!(outcome.is_ok(), !abrupt, "{all}/{kind}/{phase}/{abrupt}");
    assert_call_kept_roots(&vm, &handles, &values, roots, calls);
    match outcome {
        Ok(value) => assert_eq!(
            vm.to_string(&program, value).unwrap(),
            fallback_replacement(all, kind),
            "{all}/{kind}/{phase}"
        ),
        Err(error) => assert_eq!(thrown_kind(&mut vm, &program, &error), phase),
    }
    assert_handles_collected(&mut vm, &program, handles);
}

#[test]
fn string_split_roots_protocol_and_conversion_inputs() {
    for compile in [
        Engine::specialize as Compile,
        Engine::specialize_unspecialized,
    ] {
        for (custom, phases) in [
            (true, &["method", "call"][..]),
            (false, &["method", "input", "limit", "separator"][..]),
        ] {
            for phase in phases {
                for abrupt in [false, true] {
                    split_case(compile, custom, phase, abrupt);
                }
            }
        }
    }
}

fn split_case(compile: Compile, custom: bool, phase: &str, abrupt: bool) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = format!(
        r#"
                    function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function receiver(){{return {{tag:42,[Symbol.toPrimitive](hint){{hit('input');if(hint!=='string')throw {{kind:'input-hint'}};return 'a-a';}}}};}}
                    function limit(){{return {{tag:44,[Symbol.toPrimitive](hint){{hit('limit');if(hint!=='number')throw {{kind:'limit-hint'}};return 2;}}}};}}
                    function separator(){{return {{tag:43,get [Symbol.split](){{hit('method');if(!{custom})return null;return function(input,limit){{hit('call');if(this.tag!==43||input.tag!==42||limit.tag!==44)throw {{kind:'identity'}};return {{input:input,separator:this,limit:limit}};}};}},[Symbol.toPrimitive](hint){{hit('separator');if(hint!=='string')throw {{kind:'separator-hint'}};return '-';}}}};}}
                "#
    );
    let program = compile(&source, "string-split-roots.js").unwrap();
    vm.execute(&program).unwrap();
    let values = factory_results(&mut vm, &program, &["receiver", "separator", "limit"]);
    let handles = weak_handles_of(&vm, &values);
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let outcome = vm.string_split_native(&program, values[0], &values[1..]);
    assert_eq!(outcome.is_ok(), !abrupt, "{custom}/{phase}/{abrupt}");
    assert_call_kept_roots(&vm, &handles, &values, roots, calls);
    match outcome {
        Ok(value) => check_after_collection(&mut vm, &program, value, |vm| {
            if custom {
                for (key, expected) in ["input", "separator", "limit"].iter().zip(&values) {
                    let atom = vm.intern_atom(key);
                    assert_eq!(vm.own_property(value, atom), Some(*expected));
                }
            } else {
                let atom = vm.intern_atom("join");
                let join = vm.get_property(&program, value, atom).unwrap();
                let joined = vm.call_value(&program, join, value, &[]).unwrap();
                assert_eq!(vm.to_string(&program, joined).unwrap(), "a,a");
            }
        }),
        Err(error) => assert_eq!(thrown_kind(&mut vm, &program, &error), phase),
    }
    assert_handles_collected(&mut vm, &program, handles);
}

#[test]
fn decode_uri_reuses_unescaped_input_and_preserves_uri_semantics() {
    let source = r#"
      const input = 'plain café / text';
      print(decodeURI(input) === input);
      print(decodeURI('%E2%82%AC%3F') + '|' + decodeURIComponent('%E2%82%AC%3F'));
      for (const malformed of ['%', '%2', '%C0%AF', '%E0%80%AF', '%ED%A0%80']) {
        try { decodeURI(malformed); print('missing error'); }
        catch (error) { print(error.name + ':' + error.message); }
      }
    "#;
    let program = Engine::specialize(source, "decode-uri-fast-path.js").unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "true",
            "€%3F|€?",
            "URIError:URI malformed",
            "URIError:URI malformed",
            "URIError:URI malformed",
            "URIError:URI malformed",
            "URIError:URI malformed",
        ]
    );
}

#[test]
fn string_constructor_and_template_coercion_preserve_wtf16_and_original_hooks() {
    let source = r#"
      for (const text of ["\ud800", "\ud801", "\udfff", "a\ud800b", "\ud83d\ude00"]) {
        const box = new String(text);
        const log = [];
        const object = { [Symbol.toPrimitive](hint) { log.push(hint); return text; } };
        for (const actual of [String(text), box.valueOf(), `${text}`, String(object), `${object}`]) {
          if (actual !== text) throw Error('UTF-16 coercion changed original units');
        }
        if (log.join(',') !== 'string,string') throw Error('coercion hint or count');
      }
      if (String(Symbol('x')) !== 'Symbol(x)') throw Error('explicit Symbol conversion');
      for (const convert of [value => `${value}`, value => new String(value)]) {
        let caught = false;
        try { convert(Symbol('x')); } catch (error) { caught = error instanceof TypeError; }
        if (!caught) throw Error('implicit Symbol conversion accepted');
      }
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "wtf16-string-coercion.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "wtf16-string-coercion.js").unwrap(),
    ] {
        Vm::new(TestHost::default()).execute(&program).unwrap();
    }
}
