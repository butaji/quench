//! Embedding API regressions: arrays.

use super::*;

const ARRAY_SHIFT_GUARDS_SOURCE: &str = r#""
            var dense=[{value:1},undefined,3], first=dense[0];
            print(dense.shift()===first);print(dense.length);print(0 in dense);print(dense[1]);
            function make(){return [1,2,3];}var a=make(),b=make();a.shift();print(JSON.stringify(b));
            var sparse=[,2,3], inherited=Object.create(Array.prototype);
            Object.defineProperty(inherited,'0',{get(){print('inherited-get');return 7;},set(value){print('inherited-set:'+value);},configurable:true});
            Object.setPrototypeOf(sparse,inherited);print(sparse.shift());print(JSON.stringify(sparse));
            var accessor=[1,2,3];Object.defineProperty(accessor,'1',{get(){print('own-get');return 8;},set(value){print('own-set:'+value);},configurable:true});print(accessor.shift());
            var readonly=[1,2,3];Object.defineProperty(readonly,'length',{writable:false});try{readonly.shift()}catch(e){print(e instanceof TypeError);}print(readonly.length);print(readonly[0]);print(readonly[1]);print(2 in readonly);
            var sealed=Object.seal([1,2,3]);try{sealed.shift()}catch(e){print(e instanceof TypeError);}print(JSON.stringify(sealed));
            var frozen=Object.freeze([1,2]);try{frozen.shift()}catch(e){print(e instanceof TypeError);}print(JSON.stringify(frozen));
            print(Array.prototype.shift.call({0:'a',1:'b',length:2}));
            print((function(x,y){var result=Array.prototype.shift.call(arguments);return result+':'+x+':'+y+':'+arguments.length;})(1,2));
        "#;

#[test]
fn regression_array_shift_guards_preserve_order_and_copy_on_write() {
    assert_output_in_execution_modes(
        ARRAY_SHIFT_GUARDS_SOURCE,
        &[
            "true",
            "2",
            "true",
            "3",
            "[1,2,3]",
            "inherited-get",
            "inherited-set:2",
            "7",
            "inherited-get",
            "[7,3]",
            "own-get",
            "own-set:3",
            "1",
            "true",
            "3",
            "2",
            "3",
            "false",
            "true",
            "[2,3,3]",
            "true",
            "[1,2]",
            "a",
            "1:2:2:1",
        ],
    );
}

const ARRAY_SPECIES_LARGE_LENGTHS_SOURCE: &str = r#""
                var sentinel = {}, events = [];
                function source(length, species) {
                    return new Proxy([], {
                        get(target, key) {
                            if (key === 'length') {events.push('length'); return length;}
                            if (key === 'constructor') {
                                events.push('constructor');
                                return {get [Symbol.species]() {events.push('species'); return species;}};
                            }
                            return target[key];
                        },
                        has() {throw sentinel;}
                    });
                }
                function Stop(length) {events.push('construct:' + length); throw sentinel;}
                for (var method of ['map', 'slice']) {
                    events = [];
                    var input = source({valueOf() {events.push('convert'); return Infinity;}}, Stop);
                    try {Array.prototype[method].call(input, method === 'map' ? x => x : undefined);}
                    catch (error) {print(error === sentinel);}
                    print(events.join(','));
                    events = [];
                    try {Array.prototype[method].call(source(2 ** 32, Stop), method === 'map' ? x => x : undefined);}
                    catch (error) {print(error === sentinel);}
                    print(events.join(','));
                    function ObjectResult(length) {print(length); return {};}
                    try {Array.prototype[method].call(source(Infinity, ObjectResult), method === 'map' ? x => x : undefined);}
                    catch (error) {print(error === sentinel);}
                }
                events = [];
                try {Array.prototype.map.call(source(Infinity, Stop), null);}
                catch (error) {print(error instanceof TypeError);}
                print(events.join(','));
                for (var method of ['map', 'slice']) {
                    try {Array.prototype[method].call({length: Infinity}, method === 'map' ? x => x : undefined);}
                    catch (error) {print(error instanceof RangeError);}
                }
                events = [];
                try {Array.prototype.slice.call(source(Infinity, Stop), Number.MAX_SAFE_INTEGER - 3);}
                catch (error) {print(error === sentinel);}
                print(events.join(','));
            "#;

#[test]
fn regression_array_species_receives_large_lengths_before_array_limits() {
    assert_output_in_execution_modes(
        ARRAY_SPECIES_LARGE_LENGTHS_SOURCE,
        &[
            "true",
            "length,convert,constructor,species,construct:9007199254740991",
            "true",
            "length,constructor,species,construct:4294967296",
            "9007199254740991",
            "true",
            "true",
            "length,convert,constructor,species,construct:9007199254740991",
            "true",
            "length,constructor,species,construct:4294967296",
            "9007199254740991",
            "true",
            "true",
            "length",
            "true",
            "true",
            "true",
            "length,constructor,species,construct:3",
        ],
    );
}

const ARRAY_FROM_LENGTH_CONVERSION_SOURCE: &str = r#""
                var events = [];
                var source = {
                    get [Symbol.iterator]() {events.push('iterator'); return undefined;},
                    get length() {events.push('length'); return {valueOf() {events.push('convert'); return 2.9;}};},
                    get 0() {events.push('get:0'); return 4;},
                    get 1() {events.push('get:1'); return 5;}
                };
                function Target(length) {
                    events.push('construct:' + arguments.length + ':' + length);
                    return new Proxy({}, {
                        defineProperty(target, key, descriptor) {
                            events.push('define:' + key + ':' + descriptor.value);
                            return Reflect.defineProperty(target, key, descriptor);
                        },
                        set(target, key, value) {
                            events.push('set:' + key + ':' + value);
                            target[key] = value; return true;
                        }
                    });
                }
                var result = Array.from.call(Target, source, (value, index) => {
                    events.push('map:' + index); return value * 2;
                });
                print(events.join(',')); print(result.length); print(result[0] + result[1]);
                events = []; Array.from.call(Target, {length: -Infinity}); print(events.join(','));
                var sentinel = {};
                function Stop(length) {print(length); throw sentinel;}
                for (var length of [Infinity, Number.MAX_SAFE_INTEGER + 1]) {
                    try {Array.from.call(Stop, {length});} catch (error) {print(error === sentinel);}
                }
                try {Array.from({length: Infinity});} catch (error) {print(error instanceof RangeError);}
                function Reject() {return new Proxy({}, {set() {return false;}});}
                try {Array.from.call(Reject, {length: 0});} catch (error) {print(error instanceof TypeError);}
                function Throw() {return new Proxy({}, {set() {throw sentinel;}});}
                try {Array.from.call(Throw, {length: 1, 0: 9});} catch (error) {print(error === sentinel);}
                function Fixed() {return Object.defineProperty({}, 'length', {value: 1, writable: false});}
                try {Array.from.call(Fixed, {length: 1, 0: 9});} catch (error) {print(error instanceof TypeError);}
                function Typed(length) {
                    var result = new Uint8Array(length);
                    Object.defineProperty(result, 'length', {set() {throw sentinel;}});
                    return result;
                }
                var typed = Uint8Array.from.call(Typed, {length: 1.9, 0: 260}); print(typed[0]);
            "#;

#[test]
fn regression_array_from_array_like_length_conversion_and_final_set() {
    assert_output_in_execution_modes(
        ARRAY_FROM_LENGTH_CONVERSION_SOURCE,
        &[
            "iterator,length,convert,construct:1:2,get:0,map:0,define:0:8,get:1,map:1,define:1:10,set:length:2",
            "2",
            "18",
            "construct:1:0,set:length:0",
            "9007199254740991",
            "true",
            "9007199254740991",
            "true",
            "true",
            "true",
            "true",
            "true",
            "4",
        ],
    );
}

const ARRAY_SLICE_SPECIES_LENGTH_SOURCE: &str = r#""
                var events = [], retained;
                function Species(length) {
                    events.push('construct:' + length);
                    retained = new Proxy({}, {
                        defineProperty(target, key, descriptor) {
                            events.push('define:' + key + ':' + descriptor.value);
                            return Reflect.defineProperty(target, key, descriptor);
                        },
                        set(target, key, value) {
                            events.push('set:' + key + ':' + value);
                            target[key] = value;
                            return true;
                        }
                    });
                    return retained;
                }
                var source = [4, , 6];
                source.constructor = {[Symbol.species]: Species};
                var result = source.slice();
                print(events.join(','));
                print(result === retained); print(result.length); print(1 in result);
                events = []; source.slice(2, 1); print(events.join(','));
                var sentinel = {};
                source.constructor = {[Symbol.species]: function () {
                    return new Proxy({}, {set() {throw sentinel;}});
                }};
                try {source.slice();} catch (error) {print(error === sentinel);}
                source.constructor = {[Symbol.species]: function () {
                    return new Proxy({}, {set() {return false;}});
                }};
                try {source.slice();} catch (error) {print(error instanceof TypeError);}
                source.constructor = {[Symbol.species]: function () {
                    return Object.defineProperty({}, 'length', {value: 3, writable: false});
                }};
                try {source.slice();} catch (error) {print(error instanceof TypeError);}
            "#;

#[test]
fn regression_array_slice_sets_species_result_length_after_copying() {
    assert_output_in_execution_modes(
        ARRAY_SLICE_SPECIES_LENGTH_SOURCE,
        &[
            "construct:3,define:0:4,define:2:6,set:length:3",
            "true",
            "3",
            "false",
            "construct:0,set:length:0",
            "true",
            "true",
            "true",
        ],
    );
}

#[test]
fn regression_array_results_use_the_method_realm_intrinsics() {
    assert_output_in_execution_modes(
        r#"
                var other = $262.createRealm().global;
                var Original = Array, Foreign = other.Array;
                print(Array.isArray(Foreign.prototype));
                print(Object.getOwnPropertyDescriptor(Foreign.prototype, 'length').configurable);
                for (var name of ['with', 'toReversed', 'toSorted', 'toSpliced']) {
                    var result = name === 'with' ? Foreign.prototype[name].call([3, 1, 2], 1, 9) :
                        name === 'toSpliced' ? Foreign.prototype[name].call([3, 1, 2], 0, 1, 7) :
                        Foreign.prototype[name].call([3, 1, 2]);
                    print(Object.getPrototypeOf(result) === Foreign.prototype);
                    print(result instanceof Original); print(result.join(','));
                }
                var foreign = Foreign(1, 2, 3);
                print(Object.getPrototypeOf(Original.prototype.map.call(foreign, x => x)) === Original.prototype);
                print(Object.getPrototypeOf(Foreign.prototype.map.call([1, 2], x => x)) === Foreign.prototype);
                foreign.constructor = undefined;
                print(Object.getPrototypeOf(Foreign.prototype.slice.call(foreign)) === Foreign.prototype);
                var species = {}; species[Symbol.species] = Foreign;
                var input = [1, 2]; input.constructor = species;
                print(Object.getPrototypeOf(input.map(x => x)) === Foreign.prototype);
                other.eval('function arrays(...args) { return [[1, 2], args]; }');
                var views = other.arrays(3);
                print(Object.getPrototypeOf(views) === Foreign.prototype);
                print(Object.getPrototypeOf(views[0]) === Foreign.prototype);
                print(Object.getPrototypeOf(views[1]) === Foreign.prototype);
                other.Array = {get prototype() {throw new Error('mutable global Array consulted');}};
                print(Object.getPrototypeOf(Foreign.prototype.with.call([1], 0, 2)) === Foreign.prototype);
                print(Object.getPrototypeOf(Foreign.prototype.slice.call({0: 1, length: 1})) === Foreign.prototype);
                $262.gc(); print(foreign.length);
            "#,
        &[
            "true", "false", "true", "false", "3,9,2", "true", "false", "2,1,3", "true", "false",
            "1,2,3", "true", "false", "7,1,2", "true", "true", "true", "true", "true", "true",
            "true", "true", "true", "3",
        ],
    );
}

#[test]
fn regression_array_like_arguments_keep_earlier_collecting_values() {
    assert_output_in_execution_modes(
        r#"
            function list() {return {length:{valueOf() {$262.gc(); return 2;}},
                get 0() {return {rank:42};}, get 1() {$262.gc(); return {rank:43};}};}
            function called(first, second) {print(first.rank); print(second.rank);}
            Reflect.apply(called, null, list()); called.apply(null, list());
            var result = Reflect.construct(function(first,second) {this.first=first; this.second=second;}, list());
            print(result.first.rank); print(result.second.rank);
            var events=[];
            var proxy = new Proxy({}, {ownKeys() {return {length:2,
                get 0() {events.push('first'); return 'fresh-' + events.length;},
                get 1() {$262.gc(); events.push('second'); return Symbol('later');}};}});
            var keys=Reflect.ownKeys(proxy);
            print(keys[0]); print(keys[1].description); print(events.join(','));
            "#,
        &[
            "42",
            "43",
            "42",
            "43",
            "42",
            "43",
            "fresh-1",
            "later",
            "first,second",
        ],
    );
}

#[test]
fn regression_array_sort_snapshots_survive_collecting_guest_effects() {
    assert_output_in_execution_modes(
        r#"
            for (var method of ['sort', 'toSorted']) {
                for (var custom of [true, false]) {
                    var source = [0, 1, 2];
                    var written = [];
                    for (let index of [0, 1, 2]) {
                        Object.defineProperty(source, index, {
                            get() {
                                if (written[index]) return written[index];
                                $262.gc();
                                return {rank: 3 - index, toString() {$262.gc(); return String(this.rank);}};
                            },
                            set(value) {$262.gc(); written[index] = value;}
                        });
                    }
                    var result = custom ? source[method]((left, right) => {
                        $262.gc(); return {valueOf() {$262.gc(); return left.rank - right.rank;}};
                    }) : source[method]();
                    print(result.map(value => value.rank).join(','));
                    print(result === source);
                }
            }
            "#,
        &[
            "1,2,3", "true", "1,2,3", "true", "1,2,3", "false", "1,2,3", "false",
        ],
    );
}

#[test]
fn regression_array_copies_root_values_across_collecting_getters() {
    assert_output_in_execution_modes(
        r#"
            for (var method of ['with', 'toReversed', 'toSpliced']) {
                var trace = [];
                var source = [0, 1, 2];
                for (let index of [0, 1, 2]) {
                    Object.defineProperty(source, index, {get() {
                        trace.push(index);
                        $262.gc();
                        return {answer: 40 + index};
                    }});
                }
                var replacement = {answer: 99};
                var result = method === 'with' ? source.with(1, replacement)
                    : method === 'toSpliced' ? source.toSpliced(1, 1, replacement) : source.toReversed();
                print(result.map(value => value.answer).join(','));
                print(trace.join(','));
                print(Object.getPrototypeOf(result) === Array.prototype);
            }
            print(Array.prototype.with.call('abc', {valueOf() {$262.gc(); return 1;}}, 'z').join(','));
            print(Array.prototype.toSpliced.call('abc', {valueOf() {$262.gc(); return 1;}}, 1, 'z').join(','));
            "#,
        &[
            "40,99,42", "0,2", "true", "42,41,40", "2,1,0", "true", "40,99,42", "0,2", "true",
            "a,z,c", "a,z,c",
        ],
    );
}

#[test]
fn regression_flattening_species_writes_follow_each_element() {
    assert_output_in_execution_modes(
        r#"
            for (var method of ['flat', 'flatMap']) {
                var trace = [];
                var source = [1, 2];
                source.constructor = {[Symbol.species]: function() {
                    return new Proxy({}, {defineProperty(target, key, descriptor) {
                        trace.push('write' + key);
                        Object.defineProperty(target, key, descriptor);
                        return true;
                    }});
                }};
                Object.defineProperty(source, '0', {get() { trace.push('get0'); return 1; }});
                Object.defineProperty(source, '1', {get() { trace.push('get1'); return 2; }});
                var result = method === 'flat' ? source.flat() : source.flatMap(value => {
                    trace.push('map' + value);
                    return [value];
                });
                print(trace.join(','));
                print(result[0] + ',' + result[1]);
            }
            "#,
        &[
            "get0,write0,get1,write1",
            "1,2",
            "get0,map1,write0,get1,map2,write1",
            "1,2",
        ],
    );
}

#[test]
fn regression_flattening_stops_when_species_write_fails() {
    assert_output_in_execution_modes(
        r#"
            var trace = [];
            var source = [1, 2];
            source.constructor = {[Symbol.species]: function() {
                return new Proxy({}, {defineProperty() {trace.push('write'); return false;}});
            }};
            try {
                source.flatMap(value => {trace.push('map' + value); return [value];});
            } catch (error) { print(error instanceof TypeError); }
            print(trace.join(','));
            "#,
        &["true", "map1,write"],
    );
}
