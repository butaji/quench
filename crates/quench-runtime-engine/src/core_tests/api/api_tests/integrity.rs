//! Embedding API regressions: integrity.

use super::*;

#[test]
fn regression_integrity_key_snapshot_survives_collecting_traps() {
    assert_output_in_execution_modes(
        r#"
            for (var freeze of [false, true]) {
                var trace = [];
                var target = {alpha:42, beta:43};
                var proxy = new Proxy(target, {
                    preventExtensions(t) {$262.gc(); return Reflect.preventExtensions(t);},
                    ownKeys() {return ['al' + 'pha', 'be' + 'ta'];},
                    getOwnPropertyDescriptor(t,k) {$262.gc(); return Reflect.getOwnPropertyDescriptor(t,k);},
                    defineProperty(t,k,d) {$262.gc(); trace.push(k); return Reflect.defineProperty(t,k,d);}
                });
                print((freeze ? Object.freeze(proxy) : Object.seal(proxy)) === proxy);
                print(trace.join(','));
                print(freeze ? Object.isFrozen(proxy) : Object.isSealed(proxy));
                print(target.alpha + target.beta);
            }
            "#,
        &[
            "true",
            "alpha,beta",
            "true",
            "85",
            "true",
            "alpha,beta",
            "true",
            "85",
        ],
    );
}

const INTEGRITY_OBSERVES_DISAPPEARING_SNAPSHOT_PROPERTIES_SCRIPT: &str = r#"
            for (var freeze of [false, true]) {
                var target = {alpha:42, beta:43};
                Object.defineProperty(target, 'alpha', {configurable:false, writable:!freeze});
                Object.preventExtensions(target);
                var trace = [];
                var proxy = new Proxy(target, {
                    isExtensible(t) {$262.gc(); trace.push('extensible'); return Reflect.isExtensible(t);},
                    ownKeys(t) {$262.gc(); trace.push('keys'); return Reflect.ownKeys(t);},
                    getOwnPropertyDescriptor(t,k) {$262.gc(); trace.push(k); delete t.beta; return Reflect.getOwnPropertyDescriptor(t,k);}
                });
                print(freeze ? Object.isFrozen(proxy) : Object.isSealed(proxy));
                print(trace.join(','));
                target = {alpha:42, beta:43};
                trace = [];
                proxy = new Proxy(target, {
                    defineProperty(t,k,d) {$262.gc(); trace.push(k); delete t.beta; return Reflect.defineProperty(t,k,d);}
                });
                try {print((freeze ? Object.freeze(proxy) : Object.seal(proxy)) === proxy);}
                catch (error) {print(error instanceof TypeError);}
                print(trace.join(','));
                print(Object.isExtensible(target));
                print(Object.getOwnPropertyDescriptor(target, 'alpha').configurable);
                print('beta' in target);
            }
            var extensible = new Proxy({}, {ownKeys() {throw 'unexpected ownKeys';}});
            print(Object.isFrozen(extensible));
            print(Object.isSealed(extensible));
            "#;

#[test]
fn regression_integrity_observes_disappearing_snapshot_properties() {
    assert_output_in_execution_modes(
        INTEGRITY_OBSERVES_DISAPPEARING_SNAPSHOT_PROPERTIES_SCRIPT,
        &[
            "true",
            "extensible,keys,alpha,beta",
            "true",
            "alpha,beta",
            "false",
            "false",
            "false",
            "true",
            "extensible,keys,alpha,beta",
            "true",
            "alpha",
            "false",
            "false",
            "false",
            "false",
            "false",
        ],
    );
}

#[test]
fn regression_array_length_remains_own_after_prevent_extensions() {
    assert_output_in_execution_modes(
        r#"
                function setLength(array, value) {'use strict'; array.length = value;}
                for (var initial of [0, 3]) {
                    var array = Object.preventExtensions(Array(initial));
                    setLength(array, initial); print(array.length);
                    setLength(array, 0); print(array.length);
                    setLength(array, 5); print(array.length);
                    print(Object.hasOwn(array, 'length'));
                    print(Object.getOwnPropertyDescriptor(array, 'length').configurable);
                }
                var array = Object.freeze([]), conversions = 0;
                try {setLength(array, 0);} catch (error) {print(error instanceof TypeError);}
                try {setLength(array, {valueOf() {conversions++; return 0;}});}
                catch (error) {print(error instanceof TypeError);}
                print(conversions); print(Reflect.set(array, 'length', 0));
                print(Reflect.defineProperty(array, 'length', {value: 0}));
                var prototype = Object.freeze([]), child = [];
                Object.setPrototypeOf(child, prototype);
                setLength(child, 2); print(child.length); print(Reflect.set(child, 'length', 3));
                print(child.length);
                var sealed = Object.seal([1, 2, 3]);
                setLength(sealed, 5); print(sealed.length);
                try {setLength(sealed, 0);} catch (error) {print(error instanceof TypeError);}
                print(sealed.length); print(sealed[2]);
                function args() {var value = arguments; Object.preventExtensions(value); setLength(value, 0); print(value.length);}
                args(1, 2);
            "#,
        &[
            "0", "0", "5", "true", "false", "3", "0", "5", "true", "false", "true", "true", "0",
            "false", "true", "2", "true", "3", "5", "true", "3", "3", "0",
        ],
    );
}
