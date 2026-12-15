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
    assert_prints(
        &binary_round_trip(&program, "super-order-binary.js"),
        &["5", "9"],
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
    assert_output_in_program_forms(
        SYMBOL_CONSTRUCTOR_PROTOTYPE_SOURCE,
        "symbol-descriptor.js",
        &["true"; 47],
    );
}

