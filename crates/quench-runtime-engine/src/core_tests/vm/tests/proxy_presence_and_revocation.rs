//! VM regressions: proxy presence and revocation.

use super::*;
use quench_runtime::DescriptorFields;
use quench_runtime::ResidualProgram;
use quench_runtime::heap::WeakHandle;

#[path = "proxy_presence_and_revocation/revocation.rs"]
mod revocation;

#[test]
fn array_results_survive_collections_in_proxy_traps() {
    // splice, slice and concat build their result while proxy traps run guest code
    // that allocates enough to collect.
    let source = "var churn = () => { let keep; for (let i = 0; i < 20000; i++) keep = { i, s: 'x' + i }; return keep; };\n\
         var target = []; for (let i = 0; i < 64; i++) target.push({ v: i });\n\
         var proxy = new Proxy(target, { get(t, k, r) { churn(); return Reflect.get(t, k, r); } });\n\
         var spliced = Array.prototype.splice.call(proxy, 0, 32);\n\
         var sliced = Array.prototype.slice.call(proxy, 0, 16);\n\
         var joined = Array.prototype.concat.call([], proxy, proxy).length;\n\
         var result = [spliced.length, spliced[31].v, sliced[15].v, joined, target.length].join();";
    assert_eq!(global_text(source, "result"), "32,31,47,64,32");
}

#[test]
fn proxy_reads_never_take_a_plain_object_read_cache() {
    // A proxy's own object has the shape of `{}`; a read site that cached `{}` must still
    // ask the proxy's handler (postcss-wtb: `new obj.constructor()` built a plain Object).
    let source = "class Rule {}\n\
         var proxy = new Proxy(new Rule(), { get(t, k) { return k === 'answer' ? 42 : t[k]; } });\n\
         function read(o) { return o.constructor; }\n\
         function answer(o) { return o.answer; }\n\
         for (let i = 0; i < 3; i++) { read({}); answer({ answer: 1 }); }\n\
         var result = [read(proxy).name, answer(proxy)].join();";
    assert_eq!(global_text(source, "result"), "Rule,42");
}

#[test]
fn proxy_reads_at_general_and_cached_sites_activate_the_get_trap() {
    // Reads of proxies at sites past their first execution (a loop's, a site that has cached a
    // plain object): the trap activates on the lane with the receiver, a handler without `get`
    // reads its target, a trap's result for a frozen data property is checked after it returns,
    // and a revoked proxy throws. Expected values are Node's (v26).
    let source = r#"
      var out = [], s = 0, keys = [];
      var log = new Proxy({ a: 1, b: 2 }, { get(t, k, r) { keys.push(k); return k in t ? t[k] * 10 : "none"; } });
      var plain = new Proxy({ a: 3 }, {});
      var recv = new Proxy({ get g() { return this === recvp; } }, { get(t, k, r) { return Reflect.get(t, k, r); } });
      var recvp = recv;
      for (var i = 0; i < 3000; i++) { s += log.a + plain.a; if (i % 1000 == 0) s += log.b; }
      out.push(s, keys.length, log.zz, recv.g);
      var frozen = {}; Object.defineProperty(frozen, "k", { value: 1, writable: false, configurable: false });
      var liar = new Proxy(frozen, { get() { return 2; } });
      for (var j = 0; j < 3; j++) { try { liar.k; out.push("no"); } catch (e) { out.push(e.constructor.name); } }
      var rv = Proxy.revocable({ a: 1 }, { get() { return 5; } });
      out.push(rv.proxy.a); rv.revoke();
      try { rv.proxy.a; } catch (e) { out.push(e.constructor.name); }
      function read(o) { return o.a; }
      for (var m = 0; m < 2000; m++) read(m % 2 ? log : { a: 7 });
      out.push(read(log), read({ a: 8 }));
      var result = out.join(" ");
    "#;
    assert_eq!(
        global_text(source, "result"),
        "39060 3003 none true TypeError TypeError TypeError 5 TypeError 10 8"
    );
}

/// The failure phases of the presence and deletion matrix. `coercion` is skipped for
/// symbol keys, whose key operand is not coerced.
const PRESENCE_PHASES: [&str; 13] = [
    "success",
    "skip-validation",
    "getter",
    "trap",
    "descriptor",
    "field",
    "extensible",
    "invalid-trap",
    "fallback",
    "nonconfig",
    "nonext",
    "revoked",
    "coercion",
];

#[test]
fn proxy_presence_and_delete_root_fresh_operands_and_restore_scopes() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for remove in [false, true] {
            for symbol in [false, true] {
                for phase in PRESENCE_PHASES {
                    if symbol && phase == "coercion" {
                        continue;
                    }
                    let method = if remove { "deleteProperty" } else { "has" };
                    let source = presence_operands_source(phase, method, remove);
                    let program = compile(&source, "proxy-presence-delete-roots.js").unwrap();
                    check_presence_case(
                        &program,
                        PresenceCase {
                            remove,
                            symbol,
                            phase,
                        },
                    );
                }
            }
        }
    }
}

/// One cell of the presence and deletion matrix: the operation, the key kind and the
/// failure phase the guest operands are built for.
#[derive(Clone, Copy)]
struct PresenceCase<'a> {
    remove: bool,
    symbol: bool,
    phase: &'a str,
}

impl PresenceCase<'_> {
    fn native(self) -> Native {
        if self.remove {
            Native::ReflectDeleteProperty
        } else {
            Native::ReflectHas
        }
    }
}

fn presence_operands_source(phase: &str, method: &str, remove: bool) -> String {
    format!(
        r#"
                        function operands() {{
                            var raw={{entry:42}};
                            if ('{phase}'==='nonconfig') Object.defineProperty(raw,'entry',{{configurable:false}});
                            if ('{phase}'==='nonext') Object.preventExtensions(raw);
                            var target=new Proxy(raw,{{
                                getOwnPropertyDescriptor(object,key) {{$262.gc();
                                    if ('{phase}'==='descriptor') throw {{kind:'descriptor'}};
                                    if ('{phase}'==='field') return {{value:42,writable:true,enumerable:true,get configurable() {{$262.gc();throw {{kind:'field'}};}}}};
                                    return Reflect.getOwnPropertyDescriptor(object,key);
                                }},
                                isExtensible(object) {{$262.gc();if ('{phase}'==='extensible') throw {{kind:'extensible'}};return Reflect.isExtensible(object);}}
                            }});
                            var handler={{get {method}() {{$262.gc();
                                if ('{phase}'==='getter') throw {{kind:'getter'}};
                                if ('{phase}'==='invalid-trap') return 1;
                                if ('{phase}'==='fallback') return null;
                                return function(object,key) {{$262.gc();if ('{phase}'==='trap') throw {{kind:'trap'}};
                                    return '{phase}'==='skip-validation' ? !{remove} : {remove};
                                }};
                            }}}};
                            if ('{phase}'==='revoked') {{var r=Proxy.revocable(target,handler);r.revoke();return [r.proxy,raw];}}
                            return [new Proxy(target,handler),raw];
                        }}
                        function keyOperand() {{return {{toString() {{$262.gc();throw {{kind:'coercion'}};}}}};}}
                    "#
    )
}

fn check_presence_case(program: &ResidualProgram, case: PresenceCase) {
    let PresenceCase {
        remove,
        symbol,
        phase,
    } = case;
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let (proxy, raw) = presence_operands(&mut vm, program);
    let key = presence_key(&mut vm, program, case);
    if symbol {
        define_presence_entry(&mut vm, program, raw, key, phase);
    }
    let handles = [proxy, key].map(|value| vm.heap.weak_handle(value).unwrap());
    let roots = vm.heap.root_count_for_test();
    let calls = vm.active.call_roots.len();
    let result = vm.call_reflect_native(program, case.native(), &[proxy, key]);
    assert_eq!(
        result.is_ok(),
        matches!(phase, "success" | "skip-validation" | "fallback"),
        "remove={remove} symbol={symbol} {phase}"
    );
    assert_eq!(vm.heap.root_count_for_test(), roots);
    assert_eq!(vm.active.call_roots.len(), calls);
    match result {
        Ok(result) => assert_presence_ok(&vm, case, result, [proxy, key], handles),
        Err(error) => assert_presence_error(&mut vm, program, phase, &error),
    }
    vm.collect_now(program);
    for handle in handles {
        assert!(
            vm.heap.weak_value(handle).is_none(),
            "remove={remove} symbol={symbol} {phase}"
        );
    }
}

fn presence_operands(vm: &mut Vm, program: &ResidualProgram) -> (Value, Value) {
    let atom = vm.intern_atom("operands");
    let factory = vm.own_property(vm.realm.globals, atom).unwrap();
    let values = vm
        .call_value(program, factory, Value::UNDEFINED, &[])
        .unwrap();
    vm.heap
        .array_values(values)
        .map(|elements| (elements[0], elements[1]))
        .expect("operands")
}

fn presence_key(vm: &mut Vm, program: &ResidualProgram, case: PresenceCase) -> Value {
    if case.symbol {
        vm.heap
            .alloc_symbol(Some(
                "entry".into(),
            ))
    } else if case.phase == "coercion" {
        let atom = vm.intern_atom("keyOperand");
        let factory = vm.own_property(vm.realm.globals, atom).unwrap();
        vm.call_value(program, factory, Value::UNDEFINED, &[])
            .unwrap()
    } else {
        vm.heap.alloc_string("entry".into())
    }
}

fn define_presence_entry(
    vm: &mut Vm,
    program: &ResidualProgram,
    raw: Value,
    key: Value,
    phase: &str,
) {
    if phase == "nonext" {
        vm.set_object_extensible(raw, true).unwrap();
    }
    vm.define_property_or_throw(
        program,
        raw,
        key,
        DescriptorFields::<Value> {
            configurable: Some(phase != "nonconfig"),
            ..DescriptorFields::<Value>::data(Value::number(42.0))
        },
    )
    .unwrap();
    if phase == "nonext" {
        vm.set_object_extensible(raw, false).unwrap();
    }
}

fn assert_presence_ok(
    vm: &Vm,
    case: PresenceCase,
    result: Value,
    [proxy, key]: [Value; 2],
    handles: [WeakHandle; 2],
) {
    let PresenceCase {
        remove,
        symbol,
        phase,
    } = case;
    let expected = match phase {
        "fallback" => true,
        "skip-validation" => !remove,
        _ => remove,
    };
    assert_eq!(result, Vm::integrity_bool(expected));
    assert_eq!(
        vm.heap.weak_value(handles[0]),
        Some(proxy),
        "remove={remove} symbol={symbol} {phase}"
    );
    assert_eq!(vm.heap.weak_value(handles[1]), Some(key));
    assert!(if symbol {
        matches!(vm.heap.symbol_description(key).flatten(), Some(name) if name == "entry")
    } else {
        vm.heap
            .string(key)
            .is_some_and(|name| name.host_string() == "entry")
    });
}

fn assert_presence_error(vm: &mut Vm, program: &ResidualProgram, phase: &str, error: &JsError) {
    if matches!(phase, "invalid-trap" | "nonconfig" | "nonext" | "revoked") {
        assert!(vm.format_error(program, error).contains("TypeError"));
    } else {
        let atom = vm.intern_atom("kind");
        let kind = vm
            .own_property(error.thrown_value().unwrap(), atom)
            .unwrap();
        assert_eq!(vm.to_string(program, kind).unwrap(), phase);
    }
}

#[test]
fn private_field_initialization_does_not_follow_proxy_prototypes() {
    let source = r#"
      const events=[];
      const prototype=new Proxy({}, {
        get(){events.push('get');throw Error('public get');},
        set(){events.push('set');throw Error('public set');},
        getOwnPropertyDescriptor(){events.push('descriptor');throw Error('public descriptor');},
        getPrototypeOf(){events.push('prototype');throw Error('public prototype');}
      });
      class ReturnValue { constructor(value){return value;} }
      class Stamp extends ReturnValue {
        #value;
        constructor(value){super(value);this.#value=42;}
        static read(value){return value.#value;}
        static has(value){return #value in value;}
      }
      const object=Object.create(prototype);
      const result=new Stamp(object);
      print(JSON.stringify([result===object,Stamp.has(object),Stamp.read(object),events]));
    "#;
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let program = compile(source, "private-proxy-prototype.js").unwrap();
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["[true,true,42,[]]"]);
    }
}

#[test]
fn first_write_observes_traps_synthesized_by_the_handler() {
    let source = r#"
        var log = [];
        var handler = new Proxy({}, {
            get(_, trap) { log.push(trap); return Reflect[trap]; }
        });
        var proxy = new Proxy({ x: 1 }, handler);
        proxy.x = 2;
        var result = log.join(',') + ':' + proxy.x;
    "#;
    assert_eq!(global_text(source, "result"), "set,getOwnPropertyDescriptor,defineProperty:2");
}
