//! Embedding API regressions: iterators.

use super::*;

#[test]
fn regression_async_iterator_protocol_is_separate_from_sync_iterator_helpers() {
    assert_output_in_execution_modes(
        r#"
function check(make) {
  var value = make();
  var generator = Object.getPrototypeOf(Object.getPrototypeOf(value));
  var asyncIterator = Object.getPrototypeOf(generator);
  print(typeof value[Symbol.iterator]);
  print(typeof value[Symbol.asyncIterator]);
  print(Object.getPrototypeOf(asyncIterator) === Object.prototype);
  print(Object.hasOwn(generator, Symbol.asyncIterator));
  print([typeof value.map, typeof value.take, typeof value[Symbol.dispose]].join(' '));
  print(value[Symbol.asyncIterator]() === value);
  print(Object.keys(Object.getOwnPropertyDescriptor(asyncIterator, Symbol.asyncIterator)).join(','));
}
check(function () { return (async function* () { yield 1; })(); });
check(function () { return new (Object.getPrototypeOf(async function* () {}).constructor)('yield 1')(); });
            "#,
        &[
            "undefined",
            "function",
            "true",
            "false",
            "undefined undefined undefined",
            "true",
            "value,writable,enumerable,configurable",
            "undefined",
            "function",
            "true",
            "false",
            "undefined undefined undefined",
            "true",
            "value,writable,enumerable,configurable",
        ],
    );
}

#[test]
fn regression_destructuring_iterator_close_preserves_live_parameters_and_abrupt_values() {
    let source = r#"
var kept={value:11}, reason={}, closed=0;
function assignment(first,second){[second]=[7];print(first===kept && second===7);}
function binding(first){const [local]=[2];print(first===kept && local===2);}
function nested(first,second){[second]=[[3]];const [nested]=second;print(first===kept && nested===3);}
function exhausted(first){const [a,...rest]=[];print(first===kept && a===undefined && rest.length===0);}
function abrupt(first){
 const iterator={[Symbol.iterator](){return this},next(){return {value:undefined,done:false}},return(){closed++;throw 'close-error'}};
 try{let [value=(()=>{throw reason})()]=iterator;}catch(error){print(first===kept && error===reason && closed===1);}
}
function closeFailure(first){const iterator={[Symbol.iterator](){return this},next(){return {value:1,done:false}},return(){throw reason}};
 try{let [value]=iterator;}catch(error){print(first===kept && error===reason);}
}
assignment(kept,0);binding(kept);nested(kept,0);exhausted(kept);abrupt(kept);closeFailure(kept);
function* suspended(first){let value;[value]=[9];yield first===kept;const [other]=[4];return first===kept && value===9 && other===4;}
const generator=suspended(kept);print(generator.next().value);print(generator.next().value);
"#;
    assert_residual_round_trip(
        source,
        "destructuring-live-parameters.js",
        "quench-destructure-live",
        &["true"; 8],
    );
}

/// Compiles `source` both specialized and unspecialized, round-trips each residual
/// through a binary file, and checks every decoded copy prints `expected`.
fn assert_residual_round_trip(source: &str, file: &str, temp_stem: &str, expected: &[&str]) {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, file).unwrap();
        let path = std::env::temp_dir().join(format!("{temp_stem}-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            Runtime::new(host).execute(&program).unwrap();
            assert_eq!(output.lines().as_slice(), expected);
        }
    }
}

#[test]
fn regression_group_by_retains_values_across_collecting_callbacks() {
    assert_output_in_execution_modes(
        r#"
            for (var group of [Map.groupBy, Object.groupBy]) {
                var nextReads = 0;
                var source = {[Symbol.iterator]() {
                    var index = 0;
                    return {get next() {
                        nextReads++; $262.gc();
                        return function() {
                            $262.gc();
                            if (index === 3) return {done: true};
                            return {get done() {$262.gc(); return false;}, get value() {$262.gc(); return {rank: ++index};}};
                        };
                    }};
                }};
                var result = group(source, function(value, index) {$262.gc(); return value.rank % 2;});
                var odd = group === Map.groupBy ? result.get(1) : result[1];
                var even = group === Map.groupBy ? result.get(0) : result[0];
                print(odd.map(value => value.rank).join(','));
                print(even[0].rank);
                print(nextReads);
            }
            var grouped = Map.groupBy([1, 2], function(value) {$262.gc(); return {rank: value};});
            print(Array.from(grouped.keys()).map(key => key.rank).join(','));
            print(Map.groupBy([1], () => -0).keys().next().value === 0);
            print(Object.is(Map.groupBy([1], () => -0).keys().next().value, -0));
            "#,
        &["1,3", "2", "1", "1,3", "2", "1", "1,2", "true", "false"],
    );
}

#[test]
fn regression_group_by_preserves_iterator_abrupt_completion() {
    assert_output_in_execution_modes(
        r#"
            for (var group of [Map.groupBy, Object.groupBy]) {
                for (var phase of ['next', 'done', 'value', 'callback']) {
                    var closes = 0;
                    var source = {[Symbol.iterator]() {return {
                        next() {
                            $262.gc();
                            if (phase === 'next') throw {kind: phase};
                            return {get done() {$262.gc(); if (phase === 'done') throw {kind: phase}; return false;},
                                get value() {$262.gc(); if (phase === 'value') throw {kind: phase}; return 1;}};
                        },
                        get return() {closes++; $262.gc(); return function() {$262.gc(); throw {kind: 'close'};};}
                    };}};
                    try {group(source, function() {$262.gc(); throw {kind: phase};}); print(false);}
                    catch (error) {print(error.kind);}
                    print(closes);
                }
            }
            var closes = 0;
            var source = {[Symbol.iterator]() {return {next() {return {value: 1, done: false};},
                get return() {closes++; $262.gc(); throw {kind: 'close'};}};}};
            try {Object.groupBy(source, function() {return {[Symbol.toPrimitive]() {$262.gc(); throw {kind: 'key'};}};}); print(false);}
            catch (error) {print(error.kind);}
            print(closes);
            var result = Object.groupBy([{rank: 42}], function() {return {[Symbol.toPrimitive]() {$262.gc(); return '__proto__';}};});
            print(Object.getPrototypeOf(result) === null);
            print(result.__proto__[0].rank);
            var descriptor = Object.getOwnPropertyDescriptor(result, '__proto__');
            print(descriptor.writable && descriptor.enumerable && descriptor.configurable);
            "#,
        &[
            "next", "0", "done", "0", "value", "0", "callback", "1", "next", "0", "done", "0",
            "value", "0", "callback", "1", "key", "1", "true", "42", "true",
        ],
    );
}

/// JavaScript source for `regression_from_entries_retains_collecting_entry_operands`.
const REGRESSION_FROM_ENTRIES_RETAINS_COLLECTING_ENTRY_OPERANDS_SOURCE: &str = r#"
            var reads = 0;
            var symbol = Symbol('entry');
            var events = [];
            var source = {[Symbol.iterator]() {var index = 0; return {get next() {
                reads++; $262.gc(); return function() {
                    $262.gc(); if (index === 2) return {done:true};
                    var rank = ++index;
                    return {get done() {$262.gc(); return false;}, get value() {
                        $262.gc(); return {get 0() {
                            events.push('key'); $262.gc();
                            return {[Symbol.toPrimitive]() {events.push('convert'); $262.gc(); return rank === 1 ? '__proto__' : symbol;}};
                        }, get 1() {events.push('value'); $262.gc(); return {rank:rank};}};
                    }};
                };
            }};}};
            var result = Object.fromEntries(source);
            print(reads);
            print(events.join(','));
            print(Object.getPrototypeOf(result) === Object.prototype);
            print(result.__proto__.rank);
            print(result[symbol].rank);
            var descriptor = Object.getOwnPropertyDescriptor(result, '__proto__');
            print(descriptor.writable && descriptor.enumerable && descriptor.configurable);
            print(Reflect.ownKeys(result).length);
            var realm = $262.createRealm();
            var foreignObject = realm.global.Object;
            var fromEntries = foreignObject.fromEntries;
            var prototype = foreignObject.prototype;
            Object.defineProperty(realm.global, 'Object', {configurable:true, get() {$262.gc(); throw 'global-read';}});
            var foreign = fromEntries([['answer', 42]]);
            print(Object.getPrototypeOf(foreign) === prototype);
            print(foreign.answer);
            "#;

#[test]
fn regression_from_entries_retains_collecting_entry_operands() {
    assert_output_in_execution_modes(
        REGRESSION_FROM_ENTRIES_RETAINS_COLLECTING_ENTRY_OPERANDS_SOURCE,
        &[
            "1",
            "key,value,convert,key,value,convert",
            "true",
            "1",
            "2",
            "true",
            "2",
            "true",
            "42",
        ],
    );
}

#[test]
fn regression_from_entries_avoids_descriptor_prototype_effects() {
    assert_output_in_execution_modes(
        r#"
            var calls = 0;
            var names = ['value', 'writable', 'enumerable', 'configurable', 'get', 'set', 'entry'];
            for (var name of names) {
                var descriptor = Object.create(null);
                descriptor.configurable = true;
                descriptor.set = function() {calls++; $262.gc(); throw {kind:'prototype-hook'};};
                Object.defineProperty(Object.prototype, name, descriptor);
            }
            var result;
            try {result = Object.fromEntries([['entry', {rank:42}], ['entry', {rank:43}]]);}
            finally {for (var name of names) delete Object.prototype[name];}
            print(calls);
            print(result.entry.rank);
            var descriptor = Object.getOwnPropertyDescriptor(result, 'entry');
            print(descriptor.writable && descriptor.enumerable && descriptor.configurable);
            "#,
        &["0", "43", "true"],
    );
}

#[test]
fn regression_from_entries_preserves_iterator_abrupt_completion() {
    assert_output_in_execution_modes(
        r#"
            for (var phase of ['next-getter', 'next', 'done', 'value', 'entry', 'key', 'entry-value', 'convert']) {
                var closes = 0;
                var source = {[Symbol.iterator]() {return {
                    get next() {$262.gc(); if (phase === 'next-getter') throw {kind:phase}; return function() {
                        $262.gc(); if (phase === 'next') throw {kind:phase};
                        return {get done() {$262.gc(); if (phase === 'done') throw {kind:phase}; return false;},
                            get value() {$262.gc(); if (phase === 'value') throw {kind:phase}; if (phase === 'entry') return 1;
                                return {get 0() {$262.gc(); if (phase === 'key') throw {kind:phase};
                                    return {[Symbol.toPrimitive]() {$262.gc(); throw {kind:phase};}};},
                                    get 1() {$262.gc(); if (phase === 'entry-value') throw {kind:phase}; return {rank:42};}};}}
                    ;};},
                    get return() {closes++; $262.gc(); return function() {$262.gc(); throw {kind:'close'};};}
                };}};
                try {Object.fromEntries(source); print(false);}
                catch (error) {print(phase === 'entry' ? error instanceof TypeError : error.kind === phase);}
                print(closes);
            }
            "#,
        &[
            "true", "0", "true", "0", "true", "0", "true", "0", "true", "1", "true", "1", "true",
            "1", "true", "1",
        ],
    );
}

#[test]
fn regression_iterator_close_throw_bypasses_exited_inner_catch() {
    assert_output_in_execution_modes(
        r#"
            for (var abrupt of ['return', 'break']) {
                var calls=0, caught=0, finalized=0, steps=0;
                var iterable={[Symbol.iterator](){return {
                    next(){if(++steps>3)throw 'continued after close';return {done:false};},
                    return(){calls++;throw 42;}
                };}};
                var body=abrupt==='return'
                    ? 'for(var x of iterable){try{return;}catch(e){caught++;}finally{finalized++;}}'
                    : 'for(var x of iterable){try{break;}catch(e){caught++;}finally{finalized++;}}';
                try { Function('iterable', body)(iterable); print(false); }
                catch(e) { print(e===42); }
                print(calls);print(caught);print(finalized);
            }
            "#,
        &["true", "1", "0", "1", "true", "1", "0", "1"],
    );
}

#[test]
fn regression_array_iterator_advances_before_get_and_reentrant_next() {
    assert_output_in_execution_modes(
        r#"
            for (var method of ['values','entries']) {
                var reads=0,iterator;
                var source={length:2,get 0() {$262.gc();reads++;if (reads===1) throw 'item';return 10;},1:20};
                iterator=Array.prototype[method].call(source);
                try {iterator.next();} catch (error) {print(error);}
                var value=iterator.next().value;
                print(method==='entries'?value[0]+':'+value[1]:value);
                print(reads);
                var nested,entered=false;
                source={length:2,get 0() {$262.gc();if (!entered) {entered=true;nested=iterator.next().value;}return 10;},1:20};
                iterator=Array.prototype[method].call(source);
                value=iterator.next().value;
                print(method==='entries'?value[0]+':'+value[1]:value);
                print(method==='entries'?nested[0]+':'+nested[1]:nested);
                print(iterator.next().done);
            }
            "#,
        &[
            "item", "20", "1", "10", "20", "true", "item", "1:20", "1", "0:10", "1:20", "true",
        ],
    );
}

#[test]
fn regression_iterator_step_rejects_primitive_before_done_access() {
    assert_output_in_execution_modes(
        r#"
            var reads = 0;
            Object.defineProperty(Number.prototype,'done',{get:function() {reads++;return true;}});
            for (var Consumer of [Map, Set, WeakMap, WeakSet]) {
                var iterator = Iterator.from({next:function() {$262.gc();return 42;}});
                try {new Consumer(iterator); print(false);} catch (error) {print(error instanceof TypeError);}
            }
            print(reads);
            "#,
        &["true", "true", "true", "true", "0"],
    );
}
