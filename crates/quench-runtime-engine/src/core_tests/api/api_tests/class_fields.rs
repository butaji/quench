//! Embedding API regressions: class fields.

use super::*;

#[test]
/// A field initializer that makes a function runs inline in the constructor, whose
/// arguments then stay in frame slots, whether its parameters bind directly or apart.
fn constructors_whose_fields_make_functions_keep_valid_layouts() {
    assert_output_in_execution_modes(
        r#"
            class Direct { read = () => this.v; constructor(v) { this.v = v; } }
            class Apart { make = function () { return 1; }; constructor(v = 2, { w } = { w: 3 }) { this.v = v + w; } }
            print(new Direct(4).read()); print(new Apart().v + new Apart().make());
            "#,
        &["4", "6"],
    );
}

#[test]
fn regression_instance_initializers_precede_defaults_in_the_class_scope() {
    assert_output_in_execution_modes(
        r#"
            var scope = 'outer', body = 'outer-body', events = [];
            class Base {
                #private = (events.push('private'), 'hello');
                public = (events.push('public'), scope);
                evalRead = (events.push('eval'), eval('scope'));
                bodyRead = body;
                target = new.target;
                evalTarget = eval('new.target');
                read = () => [scope, this, eval('new.target')];
                function = function () {};
                #method() { return 'method'; }
                constructor(scope = (events.push('default'), this.#private),
                            method = (events.push('method-default'), this.#method())) {
                    var body = 'constructor-body';
                    events.push('body');
                    this.value = scope;
                    print(scope); print(method);
                }
            }
            var first = new Base();
            print(events.join(',')); events = [];
            print(first.public); print(first.evalRead); print(first.bodyRead);
            print(first.target === undefined); print(first.evalTarget === undefined);
            print(first.function.name);
            var read = first.read;
            $262.gc(); print(read()[0]); print(read()[1] === first);
            print(read()[2] === undefined);
            class Derived extends Base {
                own = (events.push('derived-field'), this.value);
                constructor(value = (events.push('derived-default'), 'provided')) {
                    events.push('before-super'); super(value);
                    events.push('after-super');
                }
            }
            var second = new Derived();
            print(second.own); print(second.public);
            print(events.join(','));
            var marker = {}, defaultCalls = 0;
            class Abrupt {
                value = (() => { throw marker; })();
                constructor(value = defaultCalls++) {}
            }
            try { new Abrupt(); } catch (error) { print(error === marker); }
            print(defaultCalls);
            class Early extends Base {
                constructor(value = this.public) { super(value); }
            }
            try { new Early(); } catch (error) { print(error.name); }
            "#,
        &[
            "hello",
            "method",
            "private,public,eval,default,method-default,body",
            "outer",
            "outer",
            "outer-body",
            "true",
            "true",
            "function",
            "outer",
            "true",
            "true",
            "provided",
            "method",
            "provided",
            "outer",
            "derived-default,before-super,private,public,eval,method-default,body,derived-field,after-super",
            "true",
            "0",
            "ReferenceError",
        ],
    );
}

#[test]
fn regression_auto_accessor_backing_fields_preserve_static_order_and_private_identity() {
    let source = r#"var log=[], symbol=Symbol('slot'), key={ [Symbol.toPrimitive]() {log.push('key');return 'computed';} }; class Base {static base=7;}
class C extends Base {
 static before=log.push('before');
 static accessor x=(log.push('x'),11);
 static accessor empty;
 static accessor [key]=(log.push('computed'),super.base);
 static accessor [symbol]=19;
 static accessor #private=23;
 static accessor evaluated=eval('super.base + this.x');
 static read(){return this.#private;} static write(v){this.#private=v;}
 static {log.push(this.x+this.computed+this.read());}
 static after=log.push('after');
}

print(log.join('|'));
print(C.x === 11); print(C.empty === undefined); print(C.computed === 7); print(C[symbol] === 19); print(C.read() === 23); print(C.evaluated === 18);
C.x=31; C.write(37); print(C.x===31); print(C.read()===37);
var descriptor=Object.getOwnPropertyDescriptor(C,'x');
print(descriptor.enumerable===false); print(descriptor.configurable===true); print(descriptor.get.name==='get x'); print(descriptor.set.name==='set x'); print(descriptor.get.length===0); print(descriptor.set.length===1);
try {descriptor.get.call({});print(false);}catch(e){print(e instanceof TypeError);}
try {descriptor.set.call({},1);print(false);}catch(e){print(e instanceof TypeError);}
class D extends C {};
try {D.x;print(false);}catch(e){print(e instanceof TypeError);}
print(Object.getOwnPropertyNames(C).includes('private')===false);
var classes=[];
for(var i=0;i<2;i++) { class Local { static accessor value=i; } classes.push(Local); }
$262.gc(); print(classes[0].value===0); print(classes[1].value===1); classes[0].value=41; print(classes[1].value===1);
class Names {
 static accessor plain=function(){};
 static accessor [symbol]=()=>{};
 static accessor #secret=function(){};
 static read(){return this.#secret.name;}
 accessor [symbol]=function(){};
}
print(Names.plain.name==='plain'); print(Names[symbol].name==='[slot]'); print(Names.read()==='#secret'); print(new Names()[symbol].name==='[slot]');
"#;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "auto-accessors.js").unwrap();
        let path =
            std::env::temp_dir().join(format!("quench-auto-accessors-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            assert_eq!(
                output.lines().as_slice(),
                &[
                    "key|before|x|computed|41|after",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true",
                    "true"
                ]
            );
        }
    }
}

#[test]
fn regression_descriptor_fields_survive_later_collecting_getters() {
    assert_output_in_execution_modes(
        r#"
            for (var define of [Object.defineProperty, Reflect.defineProperty]) {
                var target = {};
                var events = [];
                var descriptor = {enumerable:true, configurable:true,
                    get value() {events.push('value'); $262.gc(); return {rank:42};},
                    get writable() {events.push('writable'); $262.gc(); return true;}};
                define(target, 'answer', descriptor);
                print(target.answer.rank);
                print(events.join(','));
                var descriptor = {enumerable:true, configurable:true,
                    get get() {events.push('get'); $262.gc(); return function() {return 43;};},
                    get set() {events.push('set'); $262.gc(); return function(value) {this.saved = value;};}};
                define(target, 'accessor', descriptor);
                print(target.accessor);
                target.accessor = 44;
                print(target.saved);
                print(events.join(','));
            }
            "#,
        &[
            "42",
            "value,writable",
            "43",
            "44",
            "value,writable,get,set",
            "42",
            "value,writable",
            "43",
            "44",
            "value,writable,get,set",
        ],
    );
}

#[test]
fn regression_static_property_reads_respect_exotic_index_storage() {
    assert_output_in_execution_modes(
        r#"
            function first(value) {return value['0'];}
            print(first([42]));
            print(first(Object.create([43])));
            print(first(new Uint8Array([44])));
            print(first(Object.create(new Uint8Array([45]))));
            print(first(new String('x')));
            print(first(Object.create(new String('y'))));
            var prototype = {'0': 99};
            var array = []; Object.setPrototypeOf(array, prototype);
            print(first(array)); print(first(array));
            array[0] = 46;
            print(first(array));
            function invalid(value) {return value['-0'];}
            var reads = 0;
            Object.defineProperty(Uint8Array.prototype, '-0', {get() {reads++; return 99;}});
            print(invalid(new Uint8Array([47])));
            print(reads);
            "#,
        &[
            "42",
            "43",
            "44",
            "45",
            "x",
            "y",
            "99",
            "99",
            "46",
            "undefined",
            "0",
        ],
    );
}

#[test]
fn regression_legacy_accessor_records_preserve_order_and_roots() {
    assert_output_in_execution_modes(
        r#"
            var reads = 0;
            for (var method of [Object.prototype.__defineGetter__, Object.prototype.__defineSetter__]) {
                try {method.call({}, {toString() {reads++; return 'entry';}}, undefined); print(false);}
                catch (error) {print(error instanceof TypeError);}
                print(method.call(1, {toString() {$262.gc(); return 'entry';}}, function() {}) === undefined);
            }
            print(reads);
            var getter = Object.prototype.__defineGetter__, setter = Object.prototype.__defineSetter__;
            var target = {}, value, keys = [];
            var proxy = new Proxy(target, {defineProperty(object,key,descriptor) {
                keys.push(Object.keys(descriptor).join(',')); $262.gc();
                Object.setPrototypeOf(descriptor,null); return Reflect.defineProperty(object,key,descriptor);
            }});
            Object.defineProperty(Object.prototype, 'value', {configurable:true, get() {$262.gc(); throw 'inherited value';}});
            try {
                getter.call(proxy,'entry',function() {return 42;});
                setter.call(proxy,'entry',function(next) {value = next;});
                print(proxy.entry); proxy.entry = 43; print(value);
            } finally {delete Object.prototype.value;}
            print(keys.join(';'));
            "#,
        &[
            "true",
            "true",
            "true",
            "true",
            "0",
            "42",
            "43",
            "get,enumerable,configurable;set,enumerable,configurable",
        ],
    );
}

#[test]
fn regression_internal_data_records_bypass_inherited_descriptor_fields() {
    assert_output_in_execution_modes(
        r#"
            var constructorSetter = Object.getOwnPropertyDescriptor(Iterator.prototype,'constructor').set;
            var tagSetter = Object.getOwnPropertyDescriptor(Iterator.prototype,Symbol.toStringTag).set;
            var symbol = Symbol('field'), ordinary, derived, iterator = {}, binding;
            Object.defineProperty(Object.prototype,'get',{configurable:true,get() {$262.gc(); throw 'inherited get';}});
            try {
                class Ordinary {[symbol] = {rank:42}; plain = 43;}
                ordinary = new Ordinary();
                class Base {constructor() {return new Proxy({}, {defineProperty(object,key,descriptor) {
                    $262.gc(); object[key] = descriptor.value; return true;
                }});}}
                class Derived extends Base {entry = {rank:44};}
                derived = new Derived();
                constructorSetter.call(iterator,{rank:45}); tagSetter.call(iterator,'custom');
                (0,eval)('var internalRecordBinding = 46;'); binding = internalRecordBinding;
            } finally {delete Object.prototype.get; delete globalThis.internalRecordBinding;}
            print(ordinary[symbol].rank); print(ordinary.plain); print(derived.entry.rank);
            print(iterator.constructor.rank); print(iterator[Symbol.toStringTag]); print(binding);
            var descriptor = Object.getOwnPropertyDescriptor(iterator,'constructor');
            print(descriptor.writable); print(descriptor.enumerable); print(descriptor.configurable);
            "#,
        &[
            "42", "43", "44", "45", "custom", "46", "true", "true", "true",
        ],
    );
}

#[test]
fn regression_bound_has_instance_dispatches_the_target_method() {
    assert_output_in_execution_modes(
        r#"
            function C() {}
            var calls = 0, value = {tag:42};
            Object.defineProperty(C, Symbol.hasInstance, {configurable:true, value:function(v) {
                $262.gc(); calls++; return this===C && v===value;
            }});
            var bound = C.bind(null).bind(null);
            print(value instanceof bound);
            print(Function.prototype[Symbol.hasInstance].call(bound,value));
            print(calls);
            Object.defineProperty(C, Symbol.hasInstance, {get:function() {$262.gc(); throw value;}});
            try {value instanceof bound; print(false);} catch (error) {print(error===value);}
            "#,
        &["true", "true", "2", "true"],
    );
}

#[test]
fn regression_internal_definitions_ignore_descriptor_prototype_fields() {
    assert_output_in_execution_modes(
        r#"
            Object.defineProperty(Object.prototype, 'get', {configurable:true, get() {$262.gc(); throw 'inherited-get';}});
            var reflected, mapped, flattened, from;
            try {
                var descriptor = Object.create(null); descriptor.value = {rank:42}; descriptor.configurable = true;
                reflected = {}; print(Reflect.defineProperty(reflected, 'answer', descriptor));
                mapped = [1,2].map(value => value + 1);
                flattened = [[1],[2]].flat();
                from = Array.from([1,2], value => value + 2);
            } finally {delete Object.prototype.get;}
            print(reflected.answer.rank); print(mapped.join(',')); print(flattened.join(',')); print(from.join(','));
            "#,
        &["true", "42", "2,3", "1,2", "3,4"],
    );
}

#[test]
fn regression_super_initializes_instance_elements_from_lexical_this_owner() {
    assert_output_in_execution_modes(
        r#"var count=0,events=[];
class Base {constructor(v){events.push('base');this.base=v;}}
class Derived extends Base {
 field=(events.push('field'),++count); #private=(events.push('private'),7);
 read=()=>this.#private;
 constructor(path){if(path===0){super(4);}else if(path===1){(()=>super(4))();}else{(()=>()=>super(4))()();}
 print(this.base);print(this.field);print(this.#private);print(events.join(','));events=[];}
}
var first=new Derived(0),second=new Derived(1),third=new Derived(2);
$262.gc();print(first.read());print(second.read());print(third.read());
class Deferred extends Base {field=++count; constructor(){var init=()=>super(5);return {init};}}
var deferred=new Deferred();$262.gc();var value=deferred.init();print(value.base);print(value.field);
try{deferred.init();}catch(e){print(e instanceof ReferenceError);}print(count);
var attempts=0;
class Throwing extends Base {field=(()=>{attempts++;throw 9;})();constructor(){
 try{(()=>super(8))();}catch(e){print(e);}print(this.base);
 try{super(9);}catch(e){print(e instanceof ReferenceError);}print(this.base);print(attempts);}}
new Throwing();
"#,
        &[
            "4",
            "1",
            "7",
            "base,field,private",
            "4",
            "2",
            "7",
            "base,field,private",
            "4",
            "3",
            "7",
            "base,field,private",
            "7",
            "7",
            "7",
            "5",
            "4",
            "true",
            "4",
            "9",
            "8",
            "true",
            "8",
            "1",
        ],
    );
}
