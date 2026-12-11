//! Embedding API regressions: promises.

use super::*;

#[test]
fn regression_promise_keyed_combinators_resolve_each_property_before_reading_the_next() {
    assert_output_in_execution_modes(
        r#"
            function verify(name) {
                var events = [];
                var source = {get first() {events.push('get:first'); return 42;},
                    get later() {events.push('get:later'); return 43;}};
                class Constructor extends Promise {static resolve(value) {
                    events.push('resolve'); delete source.later; $262.gc();
                    return {then(resolve) {events.push('then'); resolve(value);}};
                }}
                Promise[name].call(Constructor, source).then(function(result) {
                    print(events.join(',')); print(Object.keys(result).join(','));
                    print(name === 'allKeyed' ? result.first : result.first.value);
                });
            }
            Object.defineProperty(Array.prototype, Symbol.iterator, {get() {throw 'synthetic iterator';}, configurable:true});
            verify('allKeyed'); verify('allSettledKeyed');
            "#,
        &[
            "get:first,resolve,then",
            "first",
            "42",
            "get:first,resolve,then",
            "first",
            "42",
        ],
    );
}

#[test]
fn regression_promise_combinators_keep_original_error_through_iterator_close() {
    assert_output_in_execution_modes(
        r#"
            class Constructor extends Promise {static resolve() {throw {rank:42};}}
            for (var name of ['all', 'allSettled', 'any', 'race']) {
                var iterable = {[Symbol.iterator]() {return {
                    next() {return {done:false, value:1};},
                    return() {$262.gc(); throw {rank:99};}
                };}};
                (function(name) {Promise[name].call(Constructor, iterable).catch(function(error) {print(name + ':' + error.rank);});})(name);
            }
            "#,
        &["all:42", "allSettled:42", "any:42", "race:42"],
    );
}

#[test]
fn regression_promise_keyed_combinators_root_earlier_values_during_later_getters() {
    assert_output_in_execution_modes(
        r#"
            var symbol = Symbol('entry');
            for (var name of ['allKeyed', 'allSettledKeyed']) {
                var source = {
                    get first() {return {rank:42};},
                    get [symbol]() {$262.gc(); return {rank:43};},
                    get last() {$262.gc(); return {rank:44};}
                };
                (function(name) {Promise[name](source).then(function(result) {
                    print(name === 'allKeyed' ? result.first.rank : result.first.value.rank);
                    print(name === 'allKeyed' ? result[symbol].rank : result[symbol].value.rank);
                    print(name === 'allKeyed' ? result.last.rank : result.last.value.rank);
                });})(name);
            }
            "#,
        &["42", "43", "44", "42", "43", "44"],
    );
}

#[test]
fn regression_promise_combinators_cache_and_root_iterator_next() {
    assert_output_in_execution_modes(
        r#"
            function source() {
                return {[Symbol.iterator]() {
                    var reads = 0, complete = false;
                    return {get next() {
                        print('next:' + ++reads);
                        return function() {
                            $262.gc();
                            Object.defineProperty(this, 'next', {value:function() {throw 'replacement';}});
                            if (complete) return {done:true};
                            complete = true;
                            return {done:false, value:42};
                        };
                    }};
                }};
            }
            for (var name of ['all', 'allSettled', 'any', 'race']) {
                (function(name) {Promise[name](source()).then(function(result) {
                    print(name + ':' + JSON.stringify(result));
                }, function(error) {print('rejected:' + error);});})(name);
            }
            "#,
        &[
            "next:1",
            "next:1",
            "next:1",
            "next:1",
            "all:[42]",
            "allSettled:[{\"status\":\"fulfilled\",\"value\":42}]",
            "any:42",
            "race:42",
        ],
    );
}

#[test]
fn regression_promise_combinators_root_fresh_resolve_methods() {
    assert_output_in_execution_modes(
        r#"
            class Constructor extends Promise {
                static get resolve() {return function(value) {print(this === Constructor); return Promise.resolve(value);};}
            }
            function iterable() {
                return {get [Symbol.iterator]() {$262.gc(); return function() {
                    var complete = false;
                    return {next() {$262.gc(); if (complete) return {done:true}; complete = true; return {done:false, value:42};}};
                };}};
            }
            for (var name of ['all', 'allSettled', 'any', 'race']) {
                (function(name) {Promise[name].call(Constructor, iterable()).then(function(value) {
                    print(name + ':' + JSON.stringify(value));
                }, function(error) {print(name + ':rejected:' + error.name);});})(name);
            }
            "#,
        &[
            "true",
            "true",
            "true",
            "true",
            "all:[42]",
            "allSettled:[{\"status\":\"fulfilled\",\"value\":42}]",
            "any:42",
            "race:42",
        ],
    );
}

#[test]
fn regression_promise_combinators_root_custom_capabilities_before_resolve_lookup() {
    assert_output_in_execution_modes(
        r#"
            function Constructor(executor) {
                executor(function(value) {$262.gc(); print(value.length);}, function(error) {print(error.name);});
                return {rank:42};
            }
            Object.defineProperty(Constructor, 'resolve', {get() {$262.gc(); return function(value) {return value;};}});
            print(Promise.all.call(Constructor, []).rank);
            "#,
        &["0", "42"],
    );
}

/// JavaScript source for `regression_promise_then_observes_state_after_species_and_capability_effects`.
const REGRESSION_PROMISE_THEN_OBSERVES_STATE_AFTER_SPECIES_AND_CAPABILITY_EFFECTS_SOURCE: &str = r#"
            var ordinal = 0;
            for (var phase of ['constructor', 'species', 'capability']) {
                for (var rejected of [false, true]) {
                    (function(phase, rejected, index) {
                        var settle;
                        var source = new Promise(function(resolve, reject) {settle = rejected ? reject : resolve;});
                        var value = {rank: index};
                        function effect() {
                            print('effect:' + index); $262.gc(); settle(value);
                            Object.defineProperty(source, 'constructor', {value:Promise, writable:true, configurable:true});
                            source.then(function(actual) {print('inner:' + index + ':' + (actual === value));},
                                function(actual) {print('inner:' + index + ':' + (actual === value));});
                        }
                        if (phase === 'constructor') {
                            Object.defineProperty(source, 'constructor', {get() {effect(); return Promise;}, configurable:true});
                        } else if (phase === 'species') {
                            source.constructor = {get [Symbol.species]() {effect(); return Promise;}};
                        } else {
                            source.constructor = {[Symbol.species]: function(executor) {effect(); return new Promise(executor);}};
                        }
                        source.then(function(actual) {print('outer:' + index + ':' + (actual === value)); return index;},
                            function(actual) {print('outer:' + index + ':' + (actual === value)); return index;})
                            .then(function(actual) {print('next:' + actual);});
                    })(phase, rejected, ordinal++);
                }
            }
            "#;

#[test]
fn regression_promise_then_observes_state_after_species_and_capability_effects() {
    assert_output_in_execution_modes(
        REGRESSION_PROMISE_THEN_OBSERVES_STATE_AFTER_SPECIES_AND_CAPABILITY_EFFECTS_SOURCE,
        &[
            "effect:0",
            "effect:1",
            "effect:2",
            "effect:3",
            "effect:4",
            "effect:5",
            "inner:0:true",
            "outer:0:true",
            "inner:1:true",
            "outer:1:true",
            "inner:2:true",
            "outer:2:true",
            "inner:3:true",
            "outer:3:true",
            "inner:4:true",
            "outer:4:true",
            "inner:5:true",
            "outer:5:true",
            "next:0",
            "next:1",
            "next:2",
            "next:3",
            "next:4",
            "next:5",
        ],
    );
}

#[test]
fn regression_promise_default_species_uses_method_realm_intrinsics() {
    assert_output_in_execution_modes(
        r#"
            var foreign = $262.createRealm().global;
            var home = foreign.Promise, local = Promise;
            var foreignThen = home.prototype.then, localThen = local.prototype.then;
            home.prototype.constructor = function Poison() {throw 'prototype constructor';};
            foreign.Promise = function Poison() {throw 'global constructor';};
            globalThis.Promise = function Poison() {throw 'local global constructor';};
            for (var constructor of [undefined, {[Symbol.species]: null}, {get [Symbol.species]() {$262.gc(); return undefined;}}]) {
                var source = local.resolve(42); source.constructor = constructor;
                var result = foreignThen.call(source);
                print(Object.getPrototypeOf(result) === home.prototype);
                var other = home.resolve(43); other.constructor = constructor;
                print(Object.getPrototypeOf(localThen.call(other)) === local.prototype);
            }
            "#,
        &["true", "true", "true", "true", "true", "true"],
    );
}

/// JavaScript source for `regression_promise_finally_selects_species_before_then_for_every_handler`.
const REGRESSION_PROMISE_FINALLY_SELECTS_SPECIES_BEFORE_THEN_FOR_EVERY_HANDLER_SOURCE: &str = r#"
            var foreign = $262.createRealm().global;
            var finallyMethod = foreign.Promise.prototype.finally;
            for (var handler of [undefined, 1, function() {}]) {
                var order = [];
                var source = {
                    get constructor() {order.push('constructor'); $262.gc(); return {
                        get [Symbol.species]() {order.push('species'); $262.gc(); return undefined;}
                    };},
                    get then() {order.push('then'); $262.gc(); return function(a, b) {
                        order.push('call'); print(handler === undefined || handler === 1 ? a === handler && b === handler : typeof a === 'function' && typeof b === 'function');
                        return 42;
                    };}
                };
                print(finallyMethod.call(source, handler)); print(order.join(','));
            }
            var reads = 0, marker = {};
            var invalid = {constructor: {[Symbol.species]: () => {}}, get then() {reads++; throw marker;}};
            try {finallyMethod.call(invalid);} catch (error) {print(error instanceof foreign.TypeError);}
            print(reads);
            var abrupt = {get constructor() {throw marker;}, get then() {reads++;}};
            try {finallyMethod.call(abrupt, null);} catch (error) {print(error === marker);}
            print(reads);
            for (var primitive of [1, true, 's', Symbol(), 1n]) {
                try {finallyMethod.call(primitive);} catch (error) {print(error instanceof foreign.TypeError);}
            }
            "#;

#[test]
fn regression_promise_finally_selects_species_before_then_for_every_handler() {
    assert_output_in_execution_modes(
        REGRESSION_PROMISE_FINALLY_SELECTS_SPECIES_BEFORE_THEN_FOR_EVERY_HANDLER_SOURCE,
        &[
            "true",
            "42",
            "constructor,species,then,call",
            "true",
            "42",
            "constructor,species,then,call",
            "true",
            "42",
            "constructor,species,then,call",
            "true",
            "0",
            "true",
            "0",
            "true",
            "true",
            "true",
            "true",
            "true",
        ],
    );
}

/// JavaScript source for `regression_foreign_promise_installs_distinct_methods_and_descriptors`.
const REGRESSION_FOREIGN_PROMISE_INSTALLS_DISTINCT_METHODS_AND_DESCRIPTORS_SOURCE: &str = r#"
            var foreign = $262.createRealm().global;
            var constructor = foreign.Promise;
            print(constructor !== Promise);
            var prototype = Object.getOwnPropertyDescriptor(constructor, 'prototype');
            print(prototype.writable + ',' + prototype.enumerable + ',' + prototype.configurable);
            var owners = [[constructor, 'resolve', 1], [constructor, 'reject', 1],
                [constructor, 'all', 1], [constructor, 'race', 1], [constructor, 'allSettled', 1],
                [constructor, 'any', 1], [constructor, 'try', 1], [constructor, 'withResolvers', 0],
                [constructor.prototype, 'then', 2], [constructor.prototype, 'catch', 1],
                [constructor.prototype, 'finally', 1]];
            for (var entry of owners) {
                var owner = entry[0], name = entry[1];
                var d = Object.getOwnPropertyDescriptor(owner, name);
                var local = owner === constructor ? Promise : Promise.prototype;
                print(d.value.name === name && d.value.length === entry[2] && d.value !== local[name]
                    && d.writable && !d.enumerable && d.configurable);
            }
            var getter = Object.getOwnPropertyDescriptor(constructor, Symbol.species).get;
            print(getter.call(constructor) === constructor);
            print(constructor.prototype.constructor === constructor);
            print(Object.prototype.toString.call(constructor.prototype));
            try {constructor.any.call({}, []);} catch (error) {print(error instanceof foreign.TypeError);}
            try {constructor.prototype.then.call({});} catch (error) {print(error instanceof foreign.TypeError);}
            $262.gc();
            print(constructor.prototype.then !== Promise.prototype.then);
            "#;

#[test]
fn regression_foreign_promise_installs_distinct_methods_and_descriptors() {
    assert_output_in_execution_modes(
        REGRESSION_FOREIGN_PROMISE_INSTALLS_DISTINCT_METHODS_AND_DESCRIPTORS_SOURCE,
        &[
            "true",
            "false,false,false",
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
            "[object Promise]",
            "true",
            "true",
            "true",
        ],
    );
}

#[test]
fn regression_promise_any_uses_intrinsics_after_global_replacement() {
    assert_output_in_execution_modes(
        r#"
            var home = AggregateError.prototype, arrayHome = Array.prototype;
            globalThis.AggregateError = {prototype: {poison: true}};
            var reason = {rank: 42};
            class Immediate extends Promise {
                static resolve(value) {return {then(resolve, reject) {reject(value);}};}
            }
            function inspect(error) {
                $262.gc();
                var d = Object.getOwnPropertyDescriptor(error, 'errors');
                return [Error.isError(error), Object.getPrototypeOf(error) === home,
                    Object.getPrototypeOf(error.errors) === arrayHome,
                    d.writable, d.enumerable, d.configurable,
                    error.errors.length, error.errors.length === 0 || error.errors[0] === reason].join(',');
            }
            Promise.all([
                Promise.any([]).catch(inspect),
                Promise.any([Promise.reject(reason)]).catch(inspect),
                Promise.any.call(Immediate, [reason]).catch(inspect)
            ]).then(function(results) {for (var result of results) print(result);});
            "#,
        &[
            "true,true,true,true,false,true,0,true",
            "true,true,true,true,false,true,1,true",
            "true,true,true,true,false,true,1,true",
        ],
    );
}

#[test]
fn regression_promise_any_borrowing_preserves_error_and_array_realms() {
    assert_output_in_execution_modes(
        r#"
            var foreign = $262.createRealm().global;
            var localError = AggregateError.prototype, localArray = Array.prototype;
            var foreignError = foreign.AggregateError.prototype, foreignArray = foreign.Array.prototype;
            foreign.AggregateError = {prototype: {poison: true}};
            globalThis.AggregateError = {prototype: {poison: true}};
            function inspect(error, errorHome, arrayHome) {
                $262.gc();
                return [Error.isError(error), Object.getPrototypeOf(error) === errorHome,
                    Object.getPrototypeOf(error.errors) === arrayHome, error.errors.join(',')].join(':');
            }
            function foreignCheck(error) {return inspect(error, foreignError, foreignArray);}
            function localCheck(error) {return inspect(error, localError, localArray);}
            Promise.all([
                foreign.Promise.any.call(Promise, []).catch(foreignCheck),
                foreign.Promise.any.call(Promise, [Promise.reject(1), Promise.reject(2)]).catch(foreignCheck),
                Promise.any.call(foreign.Promise, []).catch(localCheck),
                Promise.any.call(foreign.Promise, [foreign.Promise.reject(3)]).catch(localCheck)
            ]).then(function(results) {for (var result of results) print(result);});
            "#,
        &[
            "true:true:true:",
            "true:true:true:1,2",
            "true:true:true:",
            "true:true:true:3",
        ],
    );
}
