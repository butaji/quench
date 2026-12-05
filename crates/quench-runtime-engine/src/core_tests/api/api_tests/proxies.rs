//! Embedding API regressions: proxies.

use super::*;

/// JavaScript source for `regression_descriptor_projection_survives_collecting_proxy_lookup`.
const REGRESSION_DESCRIPTOR_PROJECTION_SURVIVES_COLLECTING_PROXY_LOOKUP_SOURCE: &str = r#"
            var target = {};
            var proxy = new Proxy(target, {get defineProperty() {
                $262.gc(); return function(target, key, descriptor) {
                    $262.gc(); print(Reflect.ownKeys(descriptor).join(','));
                    print(descriptor.value.rank);
                    print(typeof key === 'symbol');
                    Object.defineProperty(target, key, descriptor);
                    return true;
                };
            }});
            print(Reflect.defineProperty(proxy, {[Symbol.toPrimitive]() {$262.gc(); return Symbol('entry');}},
                {enumerable:true, configurable:true, get value() {$262.gc(); return {rank:45};},
                    get writable() {$262.gc(); return true;}}));
            print(target[Object.getOwnPropertySymbols(target)[0]].rank);
            var realm = $262.createRealm();
            var descriptor = realm.global.Object.getOwnPropertyDescriptor({answer:46}, 'answer');
            print(Object.getPrototypeOf(descriptor) === realm.global.Object.prototype);
            print(descriptor.value);
            var revocable = Proxy.revocable({rank:47}, {get defineProperty() {
                revocable.revoke(); $262.gc(); return function(target, key, descriptor) {
                    $262.gc(); print(target.rank); print(descriptor.value.rank); return true;
                };
            }});
            print(Reflect.defineProperty(revocable.proxy, 'entry', {configurable:true,
                get value() {$262.gc(); return {rank:48};}, get writable() {$262.gc(); return true;}}));
            "#;

#[test]
fn regression_descriptor_projection_survives_collecting_proxy_lookup() {
    assert_output_in_execution_modes(
        REGRESSION_DESCRIPTOR_PROJECTION_SURVIVES_COLLECTING_PROXY_LOOKUP_SOURCE,
        &[
            "value,writable,enumerable,configurable",
            "45",
            "true",
            "true",
            "45",
            "true",
            "46",
            "47",
            "48",
            "true",
        ],
    );
}

#[test]
fn regression_callable_validation_uses_proxy_target_kind() {
    assert_output_in_execution_modes(
        r#"
            var live = new Proxy(function() {return 42;}, {}), target = {};
            Object.prototype.__defineGetter__.call(target,'live',live); print(target.live);
            var revoked = Proxy.revocable(function() {}, {}); revoked.revoke();
            Object.prototype.__defineGetter__.call(target,'revoked',revoked.proxy);
            print(Object.getOwnPropertyDescriptor(target,'revoked').get === revoked.proxy);
            try {target.revoked; print(false);} catch (error) {print(error instanceof TypeError);}
            print([].map(revoked.proxy).length);
            try {JSON.parse('1',revoked.proxy); print(false);} catch (error) {print(error instanceof TypeError);}
            new Map([['entry',1]]).forEach(new Proxy(function(value) {$262.gc(); print(value);}, {}));
            new Set([2]).forEach(new Proxy(function(value) {$262.gc(); print(value);}, {}));
            print(new WeakMap().getOrInsertComputed({},new Proxy(function() {$262.gc(); return {rank:3};},{})).rank);
            var nested = function() {};
            for (var index = 0; index < 5000; index++) nested = new Proxy(nested, {});
            $262.gc(); Object.prototype.__defineSetter__.call(target,'nested',nested);
            print(Object.getOwnPropertyDescriptor(target,'nested').set === nested);
            "#,
        &["42", "true", "true", "0", "true", "1", "2", "3", "true"],
    );
}

/// JavaScript source for `regression_integrity_records_preserve_proxy_order_and_isolation`.
const REGRESSION_INTEGRITY_RECORDS_PRESERVE_PROXY_ORDER_AND_ISOLATION_SOURCE: &str = r#"
            var trace = [];
            var target = {answer:42};
            var sealed = new Proxy(target, {
                preventExtensions(t) {trace.push('prevent'); return Reflect.preventExtensions(t);},
                ownKeys(t) {trace.push('keys'); return Reflect.ownKeys(t);},
                getOwnPropertyDescriptor() {throw 'unexpected descriptor read';},
                defineProperty(t, k, d) {trace.push('define:' + k + ':' + Object.keys(d)); Object.setPrototypeOf(d, null); return Reflect.defineProperty(t, k, d);}
            });
            print(Object.seal(sealed) === sealed);
            print(trace.join(';'));
            trace = [];
            target = {answer:43, get accessor() {return 44;}};
            var frozen = new Proxy(target, {
                preventExtensions(t) {trace.push('prevent'); return Reflect.preventExtensions(t);},
                ownKeys(t) {trace.push('keys'); return Reflect.ownKeys(t);},
                getOwnPropertyDescriptor(t, k) {trace.push('get:' + k); var d = Reflect.getOwnPropertyDescriptor(t, k); Object.setPrototypeOf(d, null); return d;},
                defineProperty(t, k, d) {trace.push('define:' + k + ':' + Object.keys(d)); Object.setPrototypeOf(d, null); return Reflect.defineProperty(t, k, d);}
            });
            var poisonValue = {get() {throw 'inherited descriptor value';}, configurable:true};
            var poisonGet = {get() {throw 'inherited descriptor getter';}, configurable:true};
            Object.setPrototypeOf(poisonGet, null);
            Object.defineProperty(Object.prototype, 'value', poisonValue);
            Object.defineProperty(Object.prototype, 'get', poisonGet);
            print(Object.freeze(frozen) === frozen);
            delete Object.prototype.value;
            delete Object.prototype.get;
            print(trace.join(';'));
            print(target.answer);
            print(target.accessor);
            print(Object.isFrozen(target));
            "#;

#[test]
fn regression_integrity_records_preserve_proxy_order_and_isolation() {
    assert_output_in_execution_modes(
        REGRESSION_INTEGRITY_RECORDS_PRESERVE_PROXY_ORDER_AND_ISOLATION_SOURCE,
        &[
            "true",
            "prevent;keys;define:answer:configurable",
            "true",
            "prevent;keys;get:answer;define:answer:writable,configurable;get:accessor;define:accessor:configurable",
            "43",
            "44",
            "true",
        ],
    );
}

#[test]
fn regression_proxy_presence_and_delete_coerce_keys_before_dispatch() {
    assert_output_in_execution_modes(
        r#"
            for (var remove of [false,true]) {
                var events=[],handler={};
                Object.defineProperty(handler,remove?'deleteProperty':'has',{get() {events.push('lookup');$262.gc();return function(object,key) {events.push('trap:'+key);return true;};}});
                var source=new Proxy({},handler),key={toString() {events.push('key');$262.gc();return 'entry';}};
                print(remove?Reflect.deleteProperty(source,key):key in source);print(events.join(','));
                events=[];var revoked=Proxy.revocable({},handler);revoked.revoke();
                key={toString() {events.push('key');throw {kind:'coercion'};}};
                try {if (remove) Reflect.deleteProperty(revoked.proxy,key);else print(key in revoked.proxy);}catch(error) {print(error.kind);}
                print(events.join(','));
                events=[];revoked=Proxy.revocable({},handler);
                key={toString() {events.push('key');revoked.revoke();$262.gc();return 'entry';}};
                try {if (remove) Reflect.deleteProperty(revoked.proxy,key);else print(key in revoked.proxy);}catch(error) {print(error instanceof TypeError);}
                print(events.join(','));
            }
            "#,
        &[
            "true",
            "key,lookup,trap:entry",
            "coercion",
            "key",
            "true",
            "key",
            "true",
            "key,lookup,trap:entry",
            "coercion",
            "key",
            "true",
            "key",
        ],
    );
}

#[test]
fn regression_proxy_presence_invariants_skip_extensibility_for_frozen_properties() {
    assert_output_in_execution_modes(
        r#"
            for (var remove of [false,true]) {
                var events=[],raw={};Object.defineProperty(raw,'entry',{value:42,configurable:false});
                var target=new Proxy(raw,{getOwnPropertyDescriptor(object,key) {events.push('descriptor');$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);},isExtensible() {events.push('extensible');throw {kind:'extensible'};}});
                var source=new Proxy(target,{has() {events.push('has');return false;},deleteProperty() {events.push('delete');return true;}});
                try {if (remove) Reflect.deleteProperty(source,'entry');else Reflect.has(source,'entry');}catch(error) {print(error instanceof TypeError);}
                print(events.join(','));
                events=[];raw={entry:42};target=new Proxy(raw,{getOwnPropertyDescriptor(object,key) {events.push('descriptor');$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);},isExtensible(object) {events.push('extensible');$262.gc();return Reflect.isExtensible(object);}});
                source=new Proxy(target,{has() {events.push('has');return false;},deleteProperty() {events.push('delete');return true;}});
                print(remove?Reflect.deleteProperty(source,'entry'):Reflect.has(source,'entry'));print(events.join(','));
                Object.preventExtensions(raw);events=[];
                try {if (remove) Reflect.deleteProperty(source,'entry');else Reflect.has(source,'entry');}catch(error) {print(error instanceof TypeError);}
                print(events.join(','));
            }
            "#,
        &[
            "true",
            "has,descriptor",
            "false",
            "has,descriptor,extensible",
            "true",
            "has,descriptor,extensible",
            "true",
            "delete,descriptor",
            "true",
            "delete,descriptor,extensible",
            "true",
            "delete,descriptor,extensible",
        ],
    );
}

#[test]
fn regression_object_and_reflect_share_boolean_mutation_semantics() {
    assert_output_in_execution_modes(
        r#"
            var target={},prototype={rank:43},events=[];
            var source=new Proxy(target,{setPrototypeOf(object,proto) {events.push('set');$262.gc();return false;},preventExtensions() {events.push('prevent');$262.gc();return false;}});
            print(Reflect.setPrototypeOf(source,prototype));try {Object.setPrototypeOf(source,prototype);}catch(error) {print(error instanceof TypeError);}
            print(Reflect.preventExtensions(source));try {Object.preventExtensions(source);}catch(error) {print(error instanceof TypeError);}
            print(events.join(','));
            Object.preventExtensions(target);print(Reflect.setPrototypeOf(target,Object.getPrototypeOf(target)));print(Reflect.setPrototypeOf(target,prototype));
            try {Object.setPrototypeOf(target,prototype);}catch(error) {print(error instanceof TypeError);}
            print(Object.setPrototypeOf(Object.prototype,null)===Object.prototype);print(Reflect.setPrototypeOf(Object.prototype,prototype));
            var plain={},other=Object.create(plain);print(Reflect.setPrototypeOf(plain,other));
            var reads=0;var exotic=new Proxy({}, {getPrototypeOf() {reads++;throw new Error('cycle walk');}});
            print(Reflect.setPrototypeOf(plain,exotic));print(Object.getPrototypeOf(plain)===exotic);print(reads);
            "#,
        &[
            "false",
            "true",
            "false",
            "true",
            "set,set,prevent,prevent",
            "true",
            "false",
            "true",
            "true",
            "false",
            "false",
            "true",
            "true",
            "0",
        ],
    );
}

#[test]
fn regression_proxy_reads_keep_fresh_results_through_descriptor_validation() {
    assert_output_in_execution_modes(
        r#"
            var symbol=Symbol('entry'),events=[];
            var target=new Proxy({}, {getOwnPropertyDescriptor(object,key) {events.push('descriptor');$262.gc();return undefined;}});
            var source=new Proxy(target, {get get() {events.push('lookup');$262.gc();return function(object,key,receiver) {
                events.push('trap');return {rank:42,key:key,receiver:receiver};
            };}});
            print(source.entry.rank);print(events.join(','));events=[];
            var receiver={rank:43};var result=Reflect.get(source,symbol,receiver);
            print(result.rank);print(result.key===symbol);print(result.receiver===receiver);print(events.join(','));
            var revocable=Proxy.revocable({get entry() {$262.gc();return this.rank;}}, {get get() {revocable.revoke();$262.gc();return null;}});
            print(Reflect.get(revocable.proxy,'entry',{rank:44}));
            try {revocable.proxy.entry;}catch(error) {print(error instanceof TypeError);}
            revocable=Proxy.revocable({[symbol]:45},{get get() {revocable.revoke();$262.gc();return undefined;}});
            print(revocable.proxy[symbol]);
            try {revocable.proxy[symbol];}catch(error) {print(error instanceof TypeError);}
            "#,
        &[
            "42",
            "lookup,trap,descriptor",
            "42",
            "true",
            "true",
            "lookup,trap,descriptor",
            "44",
            "true",
            "45",
            "true",
        ],
    );
}

#[test]
fn regression_proxy_prototype_results_survive_validation_and_revocation() {
    assert_output_in_execution_modes(
        r#"
            var target=new Proxy({}, {isExtensible(object) {$262.gc();return Reflect.isExtensible(object);}});
            var source=new Proxy(target, {getPrototypeOf() {return {rank:42};}});
            print(Object.getPrototypeOf(source).rank);print(Reflect.getPrototypeOf(source).rank);
            var revocable=Proxy.revocable(Object.create({rank:43}), {get getPrototypeOf() {revocable.revoke();$262.gc();return null;}});
            print(Object.getPrototypeOf(revocable.proxy).rank);
            try {Object.getPrototypeOf(revocable.proxy);}catch(error) {print(error instanceof TypeError);}
            print(Object.getPrototypeOf('ab')===String.prototype);
            "#,
        &["42", "42", "43", "true", "true"],
    );
}

#[test]
fn regression_proxy_descriptor_coercion_and_validation_order() {
    assert_output_in_execution_modes(
        r#"
            var events=[];
            var target=new Proxy({}, {
                getOwnPropertyDescriptor() {events.push('target-desc');$262.gc();return undefined;},
                isExtensible() {events.push('extensible');$262.gc();return true;}
            });
            var source=new Proxy(target, {get getOwnPropertyDescriptor() {events.push('get-trap');$262.gc();return function() {
                events.push('trap');return {get enumerable() {events.push('enumerable');$262.gc();return true;},configurable:true,
                    get value() {events.push('value');$262.gc();return {rank:44};},writable:true};
            };}});
            var key={toString() {events.push('key');$262.gc();return 'entry';}};
            var result=Object.getOwnPropertyDescriptor(source,key);print(result.value.rank);print(events.join(','));
            events=[];result=Reflect.getOwnPropertyDescriptor(source,key);print(result.value.rank);print(events.join(','));
            events=[];
            source=new Proxy(target,{getOwnPropertyDescriptor() {events.push('trap');return undefined;}});
            print(Object.getOwnPropertyDescriptor(source,'missing'));print(events.join(','));
            "#,
        &[
            "44",
            "key,get-trap,trap,target-desc,extensible,enumerable,value",
            "44",
            "key,get-trap,trap,target-desc,extensible,enumerable,value",
            "undefined",
            "trap,target-desc",
        ],
    );
}

#[test]
fn regression_proxy_descriptor_compatibility_uses_shared_records() {
    assert_output_in_execution_modes(
        r#"
            var target={};Object.defineProperty(target,'entry',{value:1,writable:true,configurable:false});
            var descriptor={value:2,writable:true,configurable:false};
            var source=new Proxy(target,{getOwnPropertyDescriptor() {return descriptor;}});
            print(Object.getOwnPropertyDescriptor(source,'entry').value);
            descriptor.writable=false;try {Object.getOwnPropertyDescriptor(source,'entry');}catch(error) {print(error instanceof TypeError);}
            descriptor={get:undefined,configurable:false};try {Object.getOwnPropertyDescriptor(source,'entry');}catch(error) {print(error instanceof TypeError);}
            var revocable=Proxy.revocable({entry:45},{get getOwnPropertyDescriptor() {revocable.revoke();$262.gc();return undefined;}});
            print(Object.getOwnPropertyDescriptor(revocable.proxy,'entry').value);
            try {Object.getOwnPropertyDescriptor(revocable.proxy,'entry');}catch(error) {print(error instanceof TypeError);}
            var badKey={toString() {throw {kind:'key'};}};
            try {Object.getOwnPropertyDescriptor(null,badKey);}catch(error) {print(error instanceof TypeError);}
            "#,
        &["2", "true", "true", "45", "true", "true"],
    );
}

#[test]
fn regression_proxy_own_keys_checks_types_and_observable_target_invariants() {
    assert_output_in_execution_modes(
        r#"
            function outcome(action) {try {return String(action());} catch(error) {return error instanceof TypeError ? 'TypeError' : error;}}
            var events=[];
            print(outcome(function() {return Reflect.ownKeys(new Proxy({}, {ownKeys() {return {
                length:2, get 0() {events.push('invalid'); return undefined;},
                get 1() {events.push('later'); throw 'later error';}
            };}}));})); print(events.join(','));
            for (var sealed of [false,true]) {
                var events=[], target={first:42, later:43};
                Object.defineProperty(target,'first',{configurable:false});
                if (sealed) Object.preventExtensions(target);
                var inner=new Proxy(target, {isExtensible(object) {events.push('extensible'); $262.gc(); return Reflect.isExtensible(object);},
                    ownKeys(object) {events.push('target-keys'); $262.gc(); return Reflect.ownKeys(object);},
                    getOwnPropertyDescriptor(object,key) {events.push('descriptor:' + key); $262.gc(); return Reflect.getOwnPropertyDescriptor(object,key);}});
                var outer=new Proxy(inner,{ownKeys() {events.push('trap'); return ['later','first'];}});
                print(Reflect.ownKeys(outer).join(',')); print(events.join(','));
                events=[];
                print(outcome(function() {return Reflect.ownKeys(new Proxy(inner,{ownKeys() {events.push('trap'); return ['later'];}}));}));
                print(events.join(','));
            }
            "#,
        &[
            "TypeError",
            "invalid",
            "later,first",
            "trap,extensible,target-keys,descriptor:first,descriptor:later",
            "TypeError",
            "trap,extensible,target-keys,descriptor:first,descriptor:later",
            "later,first",
            "trap,extensible,target-keys,descriptor:first,descriptor:later",
            "TypeError",
            "trap,extensible,target-keys,descriptor:first,descriptor:later",
        ],
    );
}

#[test]
fn regression_property_definition_parses_once_before_proxy_effects() {
    assert_output_in_execution_modes(
        r#"
            for (var define of [Object.defineProperty, Reflect.defineProperty]) {
                var events = [];
                var input = {enumerable:true, configurable:true,
                    get value() {events.push('value'); $262.gc(); return {rank:42};},
                    get writable() {events.push('writable'); $262.gc(); return true;}};
                var target = {};
                var proxy = new Proxy(target, {get defineProperty() {events.push('trap-getter'); $262.gc();
                    return function(target, key, descriptor) {
                        events.push('trap'); $262.gc(); print(descriptor === input);
                        print(Reflect.ownKeys(descriptor).join(','));
                        Object.defineProperty(target, key, descriptor); return true;
                    };
                }});
                define(proxy, {[Symbol.toPrimitive]() {events.push('key'); $262.gc(); return 'answer';}}, input);
                print(events.join(','));
                print(target.answer.rank);
            }
            "#,
        &[
            "false",
            "value,writable,enumerable,configurable",
            "key,value,writable,trap-getter,trap",
            "42",
            "false",
            "value,writable,enumerable,configurable",
            "key,value,writable,trap-getter,trap",
            "42",
        ],
    );
}

#[test]
fn regression_reflect_definition_preserves_thrown_completion() {
    assert_output_in_execution_modes(
        r#"
            var marker = {rank:42};
            try {Reflect.defineProperty([], 'length', {value:{valueOf() {$262.gc(); throw marker;}}}); print(false);}
            catch (error) {print(error === marker);}
            try {Reflect.defineProperty([], 'length', {value:-1}); print(false);}
            catch (error) {print(error instanceof RangeError);}
            var frozen = Object.freeze({answer:1});
            print(Reflect.defineProperty(frozen, 'answer', {value:2}));
            print(Reflect.defineProperty(frozen, 'other', {value:2}));
            print(Reflect.defineProperty(new Uint8Array(0), '0', {value:2}));
            "#,
        &["true", "true", "false", "false", "false"],
    );
}

#[test]
fn regression_proxy_definition_invariants_use_original_record() {
    assert_output_in_execution_modes(
        r#"
            for (var define of [Object.defineProperty, Reflect.defineProperty]) {
                var proxy = new Proxy({}, {defineProperty(target,key,descriptor) {
                    descriptor.configurable = true; $262.gc(); return true;
                }});
                try {define(proxy, 'answer', {value:42, configurable:false}); print(false);}
                catch (error) {print(error instanceof TypeError);}
            }
            "#,
        &["true", "true"],
    );
}
