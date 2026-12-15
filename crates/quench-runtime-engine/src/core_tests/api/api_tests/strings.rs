//! Embedding API regressions: strings.

use super::*;

const REPLACEMENT_LENGTH_SOURCE: &str = r#"var large='x'.repeat(1<<20), template='$1'.repeat(1<<15);
function throwsRange(action){try{action();return false;}catch(error){return error instanceof RangeError;}}
print(throwsRange(()=>large.replace(/(.+)/g,template)));
print(throwsRange(()=>large.replaceAll(/(.+)/g,template)));
print(throwsRange(()=>large.replace(large,'$&'.repeat(1<<15))));
print(throwsRange(()=>large.replaceAll(large,'$&'.repeat(1<<15))));
var events=[],reason={},groups={get end(){events.push('get');$262.gc();throw reason;}}, rx={flags:'',exec(){return {0:large,1:large,length:2,index:0,groups};}};
try{RegExp.prototype[Symbol.replace].call(rx,large,template+'$<end>');print(false);}catch(error){print(error===reason && events.join()==='get');}
var count=0;
print(throwsRange(()=>'x'.repeat(600).replace(/x/g,()=>{count++;return large;})));
print(count===600);
print('abc'.replace(/(b)/,'$1|$01|$10|$2|$&|$`|$\'|$$')==='ab|b|b0|$2|b|a|c|$c');
print('abc'.replace(/(?<letter>b)/,'$<letter>|$<missing>|$<unterminated')==='ab||$<unterminatedc');
print('ab'.replaceAll('','$&|')==='|a|b|');
print('abc'.replace('b','$`-$&-$\'')==='aa-b-cc');
print('abc'.replaceAll('b',()=>({toString(){$262.gc();return '\ud800';}}))==='a\ud800c');
print('\ud800|\udc00'.replace(/\|/,'$`$$$\'')==='\ud800\ud800$\udc00\udc00');
var calls=0;
print('abc'.replace(/b/g,(value,index,input)=>{calls++;$262.gc();return value+index+input;})==='ab1abcc' && calls===1);
var namedGets=0,ng={get z(){namedGets++;$262.gc();return '\ud800';}}, custom={flags:'',exec(){return {0:'b',length:1,index:1,groups:ng};}};
print(RegExp.prototype[Symbol.replace].call(custom,'abc','$<z>$<z>')==='a\ud800\ud800c' && namedGets===2);
"#;

#[test]
fn regression_replacement_length_errors_preserve_effects_and_utf16() {
    assert_output_in_program_forms(REPLACEMENT_LENGTH_SOURCE, "string-growth.js", &["true"; 15]);
}

#[test]
fn regression_eval_string_literals_and_directives_share_cooked_constants() {
    let source = r#"var cases=[["\"\\u{00000000000001234}\"", "\u1234"], ["\"\\u{D800}\"", "\ud800"], ["\"\\u{10ffff}\"", "\udbff\udfff"], ["\"\\x41\\u0042\"", "AB"], ["'\\n\\t\\0'", "\n\t\u0000"], ["\"a\\\rb\"", "ab"], ["\"a\\\nb\"", "ab"], ["\"a\\\r\nb\"", "ab"], ["\"a\\\u2028b\"", "ab"], ["\"a\\\u2029b\"", "ab"], ["'a\"b'", "a\"b"], ["\"a\\\\b\"", "a\\b"]];
for(var pair of cases){print(eval(pair[0])===pair[1]);print((0,eval)(pair[0])===pair[1]);print(Function("return "+pair[0])()===pair[1]);}
print(eval('"one";"\\u1234";')==='\u1234');print(eval('"\\u1234";"use strict"')==='use strict');print(eval('"use strict";"\\u1234"')==='\u1234');
print(eval('"use\\x20strict"; with({}){}')===undefined);
print(eval('"use strict"; ; ;')==='use strict');print(eval('; ;')===undefined);
print(eval('"a"+"b"')==='ab');print((0,eval)('"a"+"b"')==='ab');
var padded='"\\u{'+'0'.repeat(65536)+'1234}"';print(eval(padded)==='\u1234');print((0,eval)(padded)==='\u1234');
for(var source of ['"\\u{}"','"\\u{110000}"','"\\xG0"']){try{eval(source);print(false);}catch(e){print(e instanceof SyntaxError);}}
"#;
    assert_output_in_program_forms(source, "eval-literals.js", &["true"; 49]);
}

const PROXY_SET_SHARES_STRING_AND_SYMBOL_SEMANTICS_SOURCE: &str = r#"
            function outcome(action) {
                try {return String(action());} catch (error) {return error instanceof TypeError ? 'TypeError' : 'other error';}
            }
            for (var key of ['entry', Symbol('entry')]) {
                var denied = new Proxy({}, {set() {return false;}});
                print(outcome(function() {return Reflect.set(denied, key, 42);}));
                print(outcome(function() {denied[key] = 42; return 'sloppy';}));
                print(outcome(function() {'use strict'; denied[key] = 42;}));
                print(outcome(function() {return Reflect.set(new Proxy({}, {set: 1}), key, 42);}));
                for (var pair of [[42, 43], [NaN, NaN], [0, -0]]) {
                    var target = {}; Object.defineProperty(target, key, {value:pair[0]});
                    print(outcome(function() {return Reflect.set(new Proxy(target, {set() {return true;}}), key, pair[1]);}));
                }
                var accessor = {}; Object.defineProperty(accessor, key, {get() {return 99;}});
                print(outcome(function() {return Reflect.set(new Proxy(accessor, {set() {return true;}}), key, 42);}));
                var receiver = {rank:43}, events = [];
                var target = {}; Object.defineProperty(target, key, {set(value) {
                    $262.gc(); events.push(this === receiver); events.push(value.rank);
                }});
                print(Reflect.set(new Proxy(target, {set:null}), key, {rank:42}, receiver));
                print(events.join(','));
                var writes = 0, target = {};
                var forwarded = new Proxy(target, {defineProperty(object, observed, descriptor) {
                    $262.gc(); writes++; print(observed === key); print(Object.keys(descriptor).join(','));
                    return Reflect.defineProperty(object, observed, descriptor);
                }});
                print(Reflect.set(forwarded, key, 44)); print(target[key]); print(writes);
                print(Reflect.set(forwarded, key, 45)); print(target[key]); print(writes);
                var revoked = Proxy.revocable({}, {}); revoked.revoke();
                print(outcome(function() {return Reflect.set(revoked.proxy, key, 42);}));
            }
            "#;

const PROXY_SET_SHARES_STRING_AND_SYMBOL_SEMANTICS_EXPECTED: &[&str] = &[
    "false",
    "sloppy",
    "TypeError",
    "TypeError",
    "TypeError",
    "true",
    "TypeError",
    "TypeError",
    "true",
    "true,42",
    "true",
    "value,writable,enumerable,configurable",
    "true",
    "44",
    "1",
    "true",
    "value",
    "true",
    "45",
    "2",
    "TypeError",
    "false",
    "sloppy",
    "TypeError",
    "TypeError",
    "TypeError",
    "true",
    "TypeError",
    "TypeError",
    "true",
    "true,42",
    "true",
    "value,writable,enumerable,configurable",
    "true",
    "44",
    "1",
    "true",
    "value",
    "true",
    "45",
    "2",
    "TypeError",
];

#[test]
fn regression_proxy_set_shares_string_and_symbol_semantics() {
    assert_output_in_execution_modes(
        PROXY_SET_SHARES_STRING_AND_SYMBOL_SEMANTICS_SOURCE,
        PROXY_SET_SHARES_STRING_AND_SYMBOL_SEMANTICS_EXPECTED,
    );
}

#[test]
fn oxc_lone_surrogate_escapes_retain_utf16_units() {
    let host = TestHost::default().with_test262();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    let program = Engine::compile(ExecutionRequest::script(
        r#"print("\uD800".length); print("\uD800".charCodeAt(0));"#,
        "surrogate.js",
    ))
    .unwrap();
    let path = std::env::temp_dir().join(format!("quench-surrogate-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    runtime.execute(&decoded).unwrap();
    assert_eq!(view.lines().as_slice(), ["1", "55296"]);
}
