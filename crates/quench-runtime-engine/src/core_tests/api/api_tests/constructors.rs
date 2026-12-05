//! Embedding API regressions: constructors.

use super::*;

const ESCAPED_ARROWS_SOURCE: &str = r#"
                var initialize, read, nestedRead, calls = 0, seenTarget;
                var instance = {value: 45};
                class Base {
                    constructor() { calls++; seenTarget = new.target; return instance; }
                }
                class Escaping extends Base {
                    constructor() {
                        initialize = () => super();
                        read = () => this;
                        nestedRead = (() => () => this)();
                    }
                }
                try { new Escaping(); } catch (error) { print(error.name); }
                for (var arrow of [read, nestedRead]) {
                    try { arrow(); } catch (error) { print(error.name); }
                }
                $262.gc();
                print(initialize() === instance);
                print(seenTarget === Escaping);
                print(read() === instance); print(nestedRead() === instance);
                try { initialize(); } catch (error) { print(error.name); }
                print(calls); print(read() === instance);
                class Active extends Base {
                    constructor() {
                        var initialize = () => super(), read = () => this;
                        var enclosing = () => {
                            initialize();
                            print(this === read());
                            print(eval('this') === read());
                        };
                        enclosing();
                        print(this === instance);
                    }
                }
                print(new Active() === instance);
                var ordinaryRead;
                class Independent extends Base {
                    constructor() {
                        function ordinary() { return () => this; }
                        ordinaryRead = ordinary();
                        super();
                    }
                }
                new Independent(); print(ordinaryRead() === undefined);
                $262.gc(); print(read() === instance);
"#;

const ESCAPED_ARROWS_OUTPUT: &[&str] = &[
    "ReferenceError",
    "ReferenceError",
    "ReferenceError",
    "true",
    "true",
    "true",
    "true",
    "ReferenceError",
    "2",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
    "true",
];

#[test]
fn regression_escaped_arrows_share_constructor_this_initialization() {
    assert_output_in_execution_modes(ESCAPED_ARROWS_SOURCE, ESCAPED_ARROWS_OUTPUT);
}

#[test]
fn regression_super_constructor_resolution_survives_residual_round_trip() {
    let source = r#"
            function Base(value) { this.value = value; }
            class Direct extends Base {
                constructor() { super((Object.setPrototypeOf(Direct, null), 5)); }
            }
            class Implicit extends Base {}
            print(new Direct().value); print(new Implicit(9).value);
        "#;
    let program = Engine::specialize(source, "super-order-binary.js").unwrap();
    let path = std::env::temp_dir().join(format!("quench-super-order-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let host = TestHost::default().with_test262();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    runtime.execute(&decoded).unwrap();
    assert_eq!(view.lines().as_slice(), ["5", "9"]);
}

#[test]
fn implicit_derived_constructor_has_zero_formal_length_and_forwards_arguments() {
    assert_output_in_execution_modes(
        r#"
            function Base(a,b,c) { this.args = Array.from(arguments); }
            class Derived extends Base {}
            class Further extends Derived {}
            class Bytes extends Uint8Array {}
            class List extends Array {}
            for (const C of [Derived,Further,Bytes,List]) {
                const d=Object.getOwnPropertyDescriptor(C,'length');
                print([C.length,d.writable,d.enumerable,d.configurable].join(','));
            }
            const value=new Further(1,2,3);
            print(value.args.join(','));
            print(value instanceof Derived && value instanceof Base);
            print(new Bytes([1,2,3]).join(','));
            print(new List('a','b').join(','));
            "#,
        &[
            "0,false,false,true",
            "0,false,false,true",
            "0,false,false,true",
            "0,false,false,true",
            "1,2,3",
            "true",
            "1,2,3",
            "a,b",
        ],
    );
}

#[test]
fn regression_derived_constructors_preserve_the_actual_superclass() {
    assert_output_in_execution_modes(
        r#"
            class Base { get answer() { return 42; } }
            class Derived extends Base {}
            print(Object.getPrototypeOf(Derived) === Base);
            print(Object.getPrototypeOf(Derived.prototype) === Base.prototype);
            print(new Derived().answer);
            class Explicit extends Base {
                constructor() {
                    super();
                    print(this === (() => this)());
                    print(this === eval('this'));
                    print((() => { eval(''); return () => super.answer; })()());
                }
            }
            new Explicit();
            class ArityBase { constructor(a, b) { this.args = [a, b]; } }
            class ArityDerived extends ArityBase {}
            class ExplicitRest extends ArityBase { constructor(...args) { super(...args); } }
            const NullDerived = class extends null {};
            print(JSON.stringify([Derived.length, ArityBase.length, ArityDerived.length, ExplicitRest.length, NullDerived.length]));
            print(JSON.stringify(new ArityDerived(1, 2).args));
            print(JSON.stringify(Object.getOwnPropertyDescriptor(ArityDerived, 'length')));
            "#,
        &[
            "true",
            "true",
            "42",
            "true",
            "true",
            "42",
            "[0,2,0,0,0]",
            "[1,2]",
            r#"{"value":0,"writable":false,"enumerable":false,"configurable":true}"#,
        ],
    );
}

const SYMBOL_CONSTRUCTOR_PROTOTYPE_SOURCE: &str = r#"var foreign=$262.createRealm().global;
for(var global of [globalThis,foreign]){
 var C=global.Symbol,proto=C.prototype,d=Object.getOwnPropertyDescriptor(C,'prototype');
 print(d.value===proto && !d.writable && !d.enumerable && !d.configurable);
 var g=Object.getOwnPropertyDescriptor(global,'Symbol');print(g.value===C && g.writable && !g.enumerable && g.configurable);
 var d=Object.getOwnPropertyDescriptor(proto,'constructor');print(d.value===C && d.writable && !d.enumerable && d.configurable);
 var replacement={};C.prototype=replacement;print(C.prototype===proto);
 try{(function(){'use strict';C.prototype=replacement;})();print(false);}catch(e){print(e instanceof TypeError);}
 print(Reflect.set(C,'prototype',replacement)===false && C.prototype===proto);
 print(Reflect.deleteProperty(C,'prototype')===false && C.prototype===proto);
 print(Reflect.defineProperty(C,'prototype',{value:proto})===true);
 for(var desc of [{value:replacement},{writable:true},{configurable:true},{enumerable:true},{get(){return proto;}}]){
  print(Reflect.defineProperty(C,'prototype',desc)===false);
  try{Object.defineProperty(C,'prototype',desc);print(false);}catch(e){print(e instanceof TypeError);}
 }
 var proxy=new Proxy(C,{get(){return replacement;}});try{proxy.prototype;print(false);}catch(e){print(e instanceof TypeError);}
 var proxy=new Proxy(C,{defineProperty(){return true;}});try{Reflect.defineProperty(proxy,'prototype',{value:replacement});print(false);}catch(e){print(e instanceof TypeError);}
 var sym=C('value'),wrapped=Object(sym);$262.gc();print(proto.valueOf.call(wrapped)===sym);
 proto.extra=17;print(proto.extra===17 && Object.isExtensible(proto));delete proto.extra;
 print(C.iterator===Symbol.iterator && C.toPrimitive===Symbol.toPrimitive);
}
print(Symbol.prototype!==foreign.Symbol.prototype && Symbol!==foreign.Symbol);
"#;

#[test]
fn regression_symbol_constructor_prototype_is_constant_in_each_realm() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(SYMBOL_CONSTRUCTOR_PROTOTYPE_SOURCE, "symbol-descriptor.js").unwrap();
        let path =
            std::env::temp_dir().join(format!("quench-symbol-descriptor-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            assert_eq!(output.lines().as_slice(), &["true"; 47]);
        }
    }
}

#[test]
fn regression_object_home_does_not_shadow_constructor_super() {
    assert_output_in_execution_modes(
        r#"
            class Base { constructor() { this.value = 7; } method() { return this.value; } }
            class Plain extends Base { constructor() { var plain = {}; super(); print(this.value); } }
            try { new Plain(); } catch (e) { print(e.name); }
            class WithMethod extends Base { constructor() { var key = {toString() { return ''; }}; super(); print(this.value); print(key.toString() === ''); } }
            try { new WithMethod(); } catch (e) { print(e.name); }
            class Deletes extends Base {
              constructor() {
                var coercions = 0, reads = 0;
                var key = {toString() { coercions++; return ''; }};
                var check = () => { try { delete super[(reads++, key)]; } catch (e) { print(e instanceof ReferenceError); } print(reads); print(coercions); };
                check(); super(); check();
                Object.setPrototypeOf(Deletes.prototype, null); check();
                print(this.value);
              }
            }
            try { new Deletes(); } catch (e) { print(e.name); }
            class Nested extends Base {
              constructor() {
                var first = {__proto__: {value: 11}, method() { return super.value; }};
                var second = {__proto__: {value: 13}, get method() { return super.value; }};
                $262.gc(); print(first.method()); print(second.method);
                var arrow = () => super(); arrow();
                print(this.value); print(super.method());
                print(first.method()); print(second.method);
              }
            }
            try { new Nested(); } catch (e) { print(e.name); }
            "#,
        // GetThisBinding precedes key evaluation; local Node differs before super().
        &[
            "7", "7", "true", "true", "0", "0", "true", "1", "0", "true", "2", "0", "7", "11",
            "13", "7", "7", "11", "13",
        ],
    );
}

#[test]
fn regression_object_method_homes_remain_distinct_from_constructor_home() {
    assert_output_in_execution_modes(
        r#"
            class Base { constructor() { this.value = 7; } method() { return this.value; } }
            class Plain extends Base { constructor() { var plain = {}; super(); print(this.value); } }
            try { new Plain(); } catch (e) { print(e.name); }
            class WithMethod extends Base { constructor() { var key = {toString() { return ''; }}; super(); print(this.value); print(key.toString() === ''); } }
            try { new WithMethod(); } catch (e) { print(e.name); }
            class Deletes extends Base {
              constructor() {
                var coercions = 0, reads = 0;
                var key = {toString() { coercions++; return ''; }};
                var check = () => { try { delete super[key]; } catch (e) { print(e instanceof ReferenceError); } print(reads); print(coercions); };
                check(); super(); check();
                Object.setPrototypeOf(Deletes.prototype, null); check();
                print(this.value);
              }
            }
            try { new Deletes(); } catch (e) { print(e.name); }
            class Nested extends Base {
              constructor() {
                var first = {__proto__: {value: 11}, method() { return super.value; }};
                var second = {__proto__: {value: 13}, get method() { return super.value; }};
                $262.gc(); print(first.method()); print(second.method);
                var arrow = () => super(); arrow();
                print(this.value); print(super.method());
                print(first.method()); print(second.method);
              }
            }
            try { new Nested(); } catch (e) { print(e.name); }
            "#,
        &[
            "7", "7", "true", "true", "0", "0", "true", "0", "0", "true", "0", "0", "7", "11",
            "13", "7", "7", "11", "13",
        ],
    );
}

#[test]
fn regression_primitive_constructor_names_survive_prototype_alias_installation() {
    assert_output_in_execution_modes(
        r#"
            var stringify = Function.prototype.toString;
            for (var constructor of [Number, String]) {
                print(constructor.name);
                print(constructor.prototype.constructor === constructor);
                var descriptor = Object.getOwnPropertyDescriptor(constructor, 'name');
                print(!descriptor.writable && !descriptor.enumerable && descriptor.configurable);
                var source = stringify.call(constructor);
                Object.defineProperty(constructor, 'name', {get() { throw 'must not read name'; }});
                print(stringify.call(constructor) === source);
            }
            "#,
        &[
            "Number", "true", "true", "true", "String", "true", "true", "true",
        ],
    );
}

#[test]
fn regression_function_constructor_classes_use_parameters_and_class_bodies() {
    assert_output_in_execution_modes(
        r#"
            class Base {constructor(value) {this.value = value;}}
            var factory = Function('Parent', 'return class Derived extends Parent { constructor(value) {super(value); this.extra = 1;} #private = 8; get twice() {return this.value * 2;} getPrivate() {return this.#private;} static marker() {return 42;} }');
            var Derived = factory(Base);
            var value = new Derived(21);
            print(value.twice);
            print(value.extra);
            print(value.getPrivate());
            print(Derived.marker());
            print(Derived.name);
            print(Object.getPrototypeOf(Derived) === Base);
            print(value instanceof Base);
            var Generator = (function*() {}).constructor;
            var generatorFactory = Generator('Parent', 'return class Derived extends Parent {field = 42;}');
            var Generated = generatorFactory(Base).next().value;
            print(new Generated().field);
            var Async = (async function() {}).constructor;
            Async('Parent', 'return class Derived extends Parent {field = 43;}')(Base).then(function(Generated) {print(new Generated().field);});
            var AsyncGenerator = (async function*() {}).constructor;
            AsyncGenerator('Parent', 'return class Derived extends Parent {field = 44;}')(Base).next().then(function(step) {print(new step.value().field);});
            "#,
        &[
            "42", "1", "8", "42", "Derived", "true", "true", "42", "43", "44",
        ],
    );
}

#[test]
fn regression_constructor_operands_survive_collecting_prototype_lookup() {
    assert_output_in_execution_modes(
        r#"
            var result = new (new Proxy(function C(value) {
                $262.gc(); this.answer = value.answer;
            }, {get(target, key, receiver) {
                if (key === 'prototype') {$262.gc(); return {};}
                return Reflect.get(target, key, receiver);
            }}))({answer: 42});
            print(result.answer);
            "#,
        &["42"],
    );
}

#[test]
fn regression_loop_targets_share_super_and_dynamic_name_references() {
    assert_output_in_execution_modes(
        r#"var seen=[];class Base{set field(value){seen.push(value);this.saved=value;}}
class Derived extends Base{run(){for(super.field of [11,13]){};for(super.field in {a:0}){};}}
var instance=new Derived();instance.run();print(seen.join(','));print(instance.saved==='a');print(Base.prototype.saved===undefined);
var outer='outer';var holder={outer:'holder'};with(holder){for(outer of ['changed']){}}print(outer);print(holder.outer);
var effects=[];var destination={};var key={toString(){effects.push('key');return 'saved';}};
var values={[Symbol.iterator](){effects.push('iterator');var done=false;return {next(){effects.push('next');if(done)return {done:true};done=true;return {done:false,value:17};}};}};
for(destination[key] of values){}print(effects.join(','));print(destination.saved);
"#,
        &[
            "11,13,a",
            "true",
            "true",
            "outer",
            "changed",
            "iterator,next,key,next",
            "17",
        ],
    );
}
