//! Embedding API regressions: class eval.

use super::*;

#[test]
fn regression_repeated_class_and_object_evaluations_own_their_home_bindings() {
    assert_output_in_execution_modes(
        r#"
                class Base { constructor() { this.base = 4; } }
                var chain = class extends Base { constructor() { super(); } };
                for (let i = 0; i < 4; i++) {
                    chain = class extends chain { constructor() { super(); } };
                }
                print(new chain().base);
                function factory() {
                    var classes = [], objects = [];
                    let enclosing = 0;
                    for (let i = 0; i < 2; i++) {
                        classes.push(class Named extends Base {
                            #value = i;
                            self() { return Named; }
                            value() { return this.#value + enclosing; }
                        });
                        objects.push({__proto__: {value: i}, read() { return super.value; }});
                        enclosing++;
                    }
                    return [classes, objects];
                }
                var result = factory(), classes = result[0], objects = result[1];
                $262.gc();
                print(new classes[0]().value()); print(new classes[1]().value());
                print(new classes[0]().self() === classes[0]);
                print(new classes[1]().self() === classes[1]);
                print(objects[0].read()); print(objects[1].read());
            "#,
        &["4", "2", "3", "true", "true", "0", "1"],
    );
}

const SUPER_CONSTRUCTOR_ORDER_SOURCE: &str = r#""
                var events = [];
                function Base(value) { events.push('base'); this.value = value; this.target = new.target; }
                class Direct extends Base {
                    constructor() { super((events.push('argument'), Object.setPrototypeOf(Direct, null), 7)); }
                }
                try { print(new Direct().value); } catch (error) { print(error.name); }
                print(events.join(','));
                events = [];
                class Spread extends Base {
                    constructor() {
                        super(...{ [Symbol.iterator]() {
                            events.push('iterator'); Object.setPrototypeOf(Spread, null);
                            var done = false;
                            return { next() {
                                events.push('next');
                                if (done) return {done: true};
                                done = true; return {value: 9, done: false};
                            }};
                        }});
                    }
                }
                try { print(new Spread().value); } catch (error) { print(error.name); }
                print(events.join(','));
                var marker = {}, argumentCalls = 0;
                class Invalid extends Base {
                    constructor() { super((argumentCalls++, (() => { throw marker; })())); }
                }
                Object.setPrototypeOf(Invalid, Math.sin);
                try { new Invalid(); } catch (error) { print(error === marker); }
                print(argumentCalls);
                class InvalidSpread extends Base {
                    constructor() { super(...{[Symbol.iterator]() { throw marker; }}); }
                }
                Object.setPrototypeOf(InvalidSpread, null);
                try { new InvalidSpread(); } catch (error) { print(error === marker); }
                class Checked extends Base {
                    constructor() { super((argumentCalls++, 1)); }
                }
                Object.setPrototypeOf(Checked, Math.sin);
                try { new Checked(); } catch (error) { print(error.name); }
                print(argumentCalls);
                var retained = Base;
                class Replaced extends Base {
                    constructor() { super((Base = function () { throw marker; }, 11)); }
                }
                print(new Replaced().value);
                Base = retained;
                class Implicit extends Base {}
                print(new Implicit(13).value);
                var prototypeReads = 0;
                var target = new Proxy(function Target() {}, {
                    get(target, key, receiver) {
                        if (key === 'prototype') { prototypeReads++; $262.gc(); }
                        return Reflect.get(target, key, receiver);
                    }
                });
                var constructed = Reflect.construct(Implicit, [17], target);
                print(constructed.value); print(prototypeReads); print(constructed.target === target);
                "#;

#[test]
fn regression_super_constructor_resolution_precedes_argument_evaluation() {
    assert_output_in_execution_modes(
        SUPER_CONSTRUCTOR_ORDER_SOURCE,
        &[
            "7",
            "argument,base",
            "9",
            "iterator,next,next,base",
            "true",
            "1",
            "true",
            "TypeError",
            "2",
            "11",
            "13",
            "17",
            "1",
            "true",
        ],
    );
}

#[test]
fn regression_dynamic_class_heritage_is_evaluated_when_the_factory_runs() {
    assert_output_in_execution_modes(
        r#"
            var reads = 0;
            var Current = class First {};
            Object.defineProperty(globalThis, 'Parent', {configurable: true, get() {reads++; $262.gc(); return Current;}});
            var factory = Function('return class Derived extends Parent {field = 42; static value = 7;}');
            print(reads);
            Current = class Second {};
            var Derived = factory();
            print(reads);
            print(Object.getPrototypeOf(Derived) === Current);
            print(new Derived().field);
            print(Derived.value);
            print(Derived.name);
            try {Derived(); print(false);} catch (error) {print(error instanceof TypeError);}
            var Missing = Function('return class Derived extends MissingParent {}');
            print(typeof Missing);
            try {Missing(); print(false);} catch (error) {print(error instanceof ReferenceError);}
            try {Function('return class Derived extends Object { missing('); print(false);}
            catch (error) {print(error instanceof SyntaxError);}
            "#,
        &[
            "0", "1", "true", "42", "7", "Derived", "true", "function", "true", "true",
        ],
    );
}

#[test]
fn regression_direct_eval_private_expressions_use_the_class_environment() {
    assert_output_in_execution_modes(
        r#"
            var Box = class {
                #value = 42;
                read() {
                    print(eval('this.#value'));
                    print(eval("'use strict'; this.#value"));
                    print(eval('this.#value += 1'));
                    var read = eval('() => this.#value');
                    $262.gc();
                    print(read());
                    print(eval('#value in this'));
                    try { eval('this.#missing'); }
                    catch (error) { print(error instanceof SyntaxError); }
                    try { (0, eval)('this.#value'); }
                    catch (error) { print(error instanceof SyntaxError); }
                    try { eval('({}).#value'); }
                    catch (error) { print(error instanceof TypeError); }
                }
            };
            new Box().read();
            "#,
        &["42", "42", "43", "43", "true", "true", "true", "true"],
    );
}

#[test]
fn regression_strict_eval_retains_method_and_private_syntax_context() {
    assert_output_in_execution_modes(
        r#"
            var Derived = class {
                #value = 43;
                field = eval('() => super.value');
                read() {
                    print(this.field());
                    print(eval('super.value'));
                    try { eval('function inner() { return super.value; }'); }
                    catch (error) { print(error instanceof SyntaxError); }
                    try { eval('this.#missing'); }
                    catch (error) { print(error instanceof SyntaxError); }
                    try { eval('(() => function eval() {})'); }
                    catch (error) { print(error instanceof SyntaxError); }
                }
            };
            Object.setPrototypeOf(Derived.prototype, { get value() { return 42; } });
            new Derived().read();
            "#,
        &["42", "42", "true", "true", "true"],
    );
}

const CLASS_ORIGINAL_SOURCE_PROGRAM: &str = r#""
print((class {}).toString());print(((class {})).toString());
var Named=class /* before name */ Named /* before body */ { /* inside */ };
print(Named.toString());
var Derived=class /* derived */ extends /* base */ Named { /* empty */ };
print(Function.prototype.toString.call(Derived));
class Declared { /* no constructor */ method(){return 1;} }
print(Declared.toString());print(Declared.prototype.method.toString());
print(eval('(class /* eval */ {})').toString());
print((class { constructor /* explicit */ () {} }).toString());
var Holder=class {static text=this.toString();};print(Holder.text);
var First=(class {});var text=First.toString();var Second=(class {x=1;});print(First.toString()===text);print(Second.toString());
var ctor=(class {});ctor.name='changed';print(ctor.toString());
"#;

const EVAL_ORIGINAL_SOURCE_PROGRAM: &str = r#""
print(eval('1 /* between */ + 2'));
print((0,eval)('1 /* between */ + 2'));
print(eval('/* leading */ (function f(){ /* body */ return 1;})').toString());
print(eval('(() => /* arrow */ 2)').toString());
function local(){let x=9;return eval('/* scope */ x');} print(local());
try{eval("/* directive */ 'use strict'; with({}){}");}catch(e){print(e instanceof SyntaxError);}
print(eval("'/* text */'"));print(eval("/[/][*]/.test('/*')"));
print(eval('/* super( # arguments */ 1'));
print(eval('/* line\n++ comment */ 1'));
class C {x=eval('/* arguments super(\n++ */ 1');} print(new C().x);
try{eval('return 1;');}catch(e){print(e instanceof SyntaxError);}
try{eval('/* comment */ return 1;');}catch(e){print(e instanceof SyntaxError);}
"#;

#[test]
fn regression_class_and_eval_retain_original_source() {
    assert_output_in_execution_modes(
        CLASS_ORIGINAL_SOURCE_PROGRAM,
        &[
            "class {}",
            "class {}",
            "class /* before name */ Named /* before body */ { /* inside */ }",
            "class /* derived */ extends /* base */ Named { /* empty */ }",
            "class Declared { /* no constructor */ method(){return 1;} }",
            "method(){return 1;}",
            "class /* eval */ {}",
            "class { constructor /* explicit */ () {} }",
            "class {static text=this.toString();}",
            "true",
            "class {x=1;}",
            "class {}",
        ],
    );
    assert_output_in_execution_modes(
        EVAL_ORIGINAL_SOURCE_PROGRAM,
        &[
            "3",
            "3",
            "function f(){ /* body */ return 1;}",
            "() => /* arrow */ 2",
            "9",
            "true",
            "/* text */",
            "true",
            "1",
            "1",
            "1",
            "true",
            "true",
        ],
    );
}

#[test]
fn regression_constructor_eval_uses_the_callers_super_and_this_binding() {
    assert_output_in_execution_modes(
        r#"var fields=0,bases=0;
class Base {constructor(v){bases++;this.v=v;}}
class Derived extends Base {
 field=++fields; #private=7;
 constructor(mode,v){
  print(eval('new.target')===Derived);
  try{eval('this');}catch(e){print(e instanceof ReferenceError);}
  if(mode===0){print(eval('super(v); this')===this);}
  else if(mode===1){(()=>eval('super(v)'))();}
  else if(mode===2){eval("eval('super(v)')");}
  else if(mode===3){eval('(()=>super(v))()');}
  else{return {init:eval('()=> {super(v); return this;}')};}
  print(eval('this.v'));print(eval('this.#private'));print(this.field);
 }
 test(){try{eval('super()');}catch(e){print(e instanceof SyntaxError);}}
}
var a=new Derived(0,4);new Derived(1,5);new Derived(2,6);new Derived(3,7);
var deferred=new Derived(4,8);$262.gc();var late=deferred.init();print(late.v);print(late.field);
try{deferred.init();}catch(e){print(e instanceof ReferenceError);}print(fields);print(bases);
a.test();
class Plain {constructor(){try{eval('super()');}catch(e){print(e instanceof SyntaxError);}}}new Plain();
class Invalid extends Base {constructor(){
 try{eval('function nested(){super();}');}catch(e){print(e instanceof SyntaxError);}
 try{(0,eval)('super()');}catch(e){print(e instanceof SyntaxError);}
 try{eval('return 1;');}catch(e){print(e instanceof SyntaxError);}
 super(9);
}}new Invalid();
"#,
        &[
            "true", "true", "true", "4", "7", "1", "true", "true", "5", "7", "2", "true", "true",
            "6", "7", "3", "true", "true", "7", "7", "4", "true", "true", "8", "5", "true", "5",
            "6", "true", "true", "true", "true", "true",
        ],
    );
}

const COMMENTED_EVAL_SUPER_HOME_SOURCE: &str = r#""
    class B {get value(){return this.marker;}}
    class D extends B {
     constructor(){super();this.marker=42;}
     method(){
      print(eval('/* retained */ super.value'));
      print(eval('super /* between */ .value'));
      print(eval('/* binary */ super.value /* between */ + 1'));
      print(eval('super.value + 2'));
      print(eval('super[/* key */ "v\\u0061lue"]'));
      var arrow=eval('/* leading */ (() => /* retained */ super.value)');
      print(arrow());print(arrow.toString());return arrow;
     }
    }
    class Field extends B {
     x=(() => {try{return eval('/* context */ super.value + arguments');}catch(e){return e instanceof SyntaxError;}})();
    }
    print(new Field().x);
    var arrow=new D().method();
    Object.setPrototypeOf(D.prototype,{get value(){return this.marker+1;}});
    print(arrow());
    try{(0,eval)('/* context */ super.value');}catch(e){print(e instanceof SyntaxError);}
    try{eval('/* context */ super.value');}catch(e){print(e instanceof SyntaxError);}
    "#;

#[test]
fn regression_commented_eval_retains_super_home_and_arrow_source() {
    assert_output_in_execution_modes(
        COMMENTED_EVAL_SUPER_HOME_SOURCE,
        &[
            "true",
            "42",
            "42",
            "43",
            "44",
            "42",
            "42",
            "() => /* retained */ super.value",
            "43",
            "true",
            "true",
        ],
    );
}
