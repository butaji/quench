//! Embedding API regressions: numbers.

use super::*;

/// JavaScript source for `regression_math_binary64_results_and_argument_coercion_match_node`.
const REGRESSION_MATH_BINARY64_RESULTS_AND_ARGUMENT_COERCION_MATCH_NODE_SOURCE: &str = r#"
const view = new DataView(new ArrayBuffer(8));
function fromBits(bits) { view.setBigUint64(0, BigInt('0x' + bits)); return view.getFloat64(0); }
function toBits(number) { view.setFloat64(0, number); return view.getBigUint64(0).toString(16).padStart(16, '0'); }
const cases = [
  ["cbrt",["0000000000000000"],"0000000000000000"],
  ["cbrt",["8000000000000000"],"8000000000000000"],
  ["cbrt",["7ff0000000000000"],"7ff0000000000000"],
  ["cbrt",["fff0000000000000"],"fff0000000000000"],
  ["cbrt",["7ff8000000000000"],"7ff8000000000000"],
  ["cbrt",["0000000000000001"],"2990000000000000"],
  ["cbrt",["8000000000000001"],"a990000000000000"],
  ["cbrt",["7fefffffffffffff"],"554428a2f98d728b"],
  ["cbrt",["ffefffffffffffff"],"d54428a2f98d728b"],
  ["cbrt",["3ff0000000000000"],"3ff0000000000000"],
  ["cbrt",["bff0000000000000"],"bff0000000000000"],
  ["cbrt",["4020000000000000"],"4000000000000000"],
  ["cbrt",["c020000000000000"],"c000000000000000"],
  ["atan2",["0000000000000000","0000000000000000"],"0000000000000000"],
  ["atan2",["0000000000000000","8000000000000000"],"400921fb54442d18"],
  ["atan2",["0000000000000000","7ff0000000000000"],"0000000000000000"],
  ["atan2",["0000000000000000","fff0000000000000"],"400921fb54442d18"],
  ["atan2",["0000000000000000","7ff8000000000000"],"7ff8000000000000"],
  ["atan2",["0000000000000000","3ff0000000000000"],"0000000000000000"],
  ["atan2",["0000000000000000","bff0000000000000"],"400921fb54442d18"],
  ["atan2",["8000000000000000","0000000000000000"],"8000000000000000"],
  ["atan2",["8000000000000000","8000000000000000"],"c00921fb54442d18"],
  ["atan2",["8000000000000000","7ff0000000000000"],"8000000000000000"],
  ["atan2",["8000000000000000","fff0000000000000"],"c00921fb54442d18"],
  ["atan2",["8000000000000000","7ff8000000000000"],"7ff8000000000000"],
  ["atan2",["8000000000000000","3ff0000000000000"],"8000000000000000"],
  ["atan2",["8000000000000000","bff0000000000000"],"c00921fb54442d18"],
  ["atan2",["7ff0000000000000","0000000000000000"],"3ff921fb54442d18"],
  ["atan2",["7ff0000000000000","8000000000000000"],"3ff921fb54442d18"],
  ["atan2",["7ff0000000000000","7ff0000000000000"],"3fe921fb54442d18"],
  ["atan2",["7ff0000000000000","fff0000000000000"],"4002d97c7f3321d2"],
  ["atan2",["7ff0000000000000","7ff8000000000000"],"7ff8000000000000"],
  ["atan2",["7ff0000000000000","3ff0000000000000"],"3ff921fb54442d18"],
  ["atan2",["7ff0000000000000","bff0000000000000"],"3ff921fb54442d18"],
  ["atan2",["fff0000000000000","0000000000000000"],"bff921fb54442d18"],
  ["atan2",["fff0000000000000","8000000000000000"],"bff921fb54442d18"],
  ["atan2",["fff0000000000000","7ff0000000000000"],"bfe921fb54442d18"],
  ["atan2",["fff0000000000000","fff0000000000000"],"c002d97c7f3321d2"],
  ["atan2",["fff0000000000000","7ff8000000000000"],"7ff8000000000000"],
  ["atan2",["fff0000000000000","3ff0000000000000"],"bff921fb54442d18"],
  ["atan2",["fff0000000000000","bff0000000000000"],"bff921fb54442d18"],
  ["atan2",["7ff8000000000000","0000000000000000"],"7ff8000000000000"],
  ["atan2",["7ff8000000000000","8000000000000000"],"7ff8000000000000"],
  ["atan2",["7ff8000000000000","7ff0000000000000"],"7ff8000000000000"],
  ["atan2",["7ff8000000000000","fff0000000000000"],"7ff8000000000000"],
  ["atan2",["7ff8000000000000","7ff8000000000000"],"7ff8000000000000"],
  ["atan2",["7ff8000000000000","3ff0000000000000"],"7ff8000000000000"],
  ["atan2",["7ff8000000000000","bff0000000000000"],"7ff8000000000000"],
  ["atan2",["3ff0000000000000","0000000000000000"],"3ff921fb54442d18"],
  ["atan2",["3ff0000000000000","8000000000000000"],"3ff921fb54442d18"],
  ["atan2",["3ff0000000000000","7ff0000000000000"],"0000000000000000"],
  ["atan2",["3ff0000000000000","fff0000000000000"],"400921fb54442d18"],
  ["atan2",["3ff0000000000000","7ff8000000000000"],"7ff8000000000000"],
  ["atan2",["3ff0000000000000","3ff0000000000000"],"3fe921fb54442d18"],
  ["atan2",["3ff0000000000000","bff0000000000000"],"4002d97c7f3321d2"],
  ["atan2",["bff0000000000000","0000000000000000"],"bff921fb54442d18"],
  ["atan2",["bff0000000000000","8000000000000000"],"bff921fb54442d18"],
  ["atan2",["bff0000000000000","7ff0000000000000"],"8000000000000000"],
  ["atan2",["bff0000000000000","fff0000000000000"],"c00921fb54442d18"],
  ["atan2",["bff0000000000000","7ff8000000000000"],"7ff8000000000000"],
  ["atan2",["bff0000000000000","3ff0000000000000"],"bfe921fb54442d18"],
  ["atan2",["bff0000000000000","bff0000000000000"],"c002d97c7f3321d2"],
  ["cbrt",["23ace6084e030408"],"36837c37a9a62e1f"],
  ["atan2",["a92a26b4ace7a7ea","a5ecdfd87b9f1b71"],"bff921fb54442d1a"],
  ["atan",["c00474a752afeb7f"],"bff32afcc7fedda6"],
  ["atan2",["55576fb73e5fd8e0","d16a68323537c0af"],"3ff921fb54442d18"]
];
for (const [name, args, expected] of cases) {
  const actual = toBits(Math[name](...args.map(fromBits)));
  if (actual !== expected) throw new Error(name + ': ' + actual + ' !== ' + expected);
}
const order=[];
const value=(name,result)=>({valueOf(){order.push(name);return result;}});
const angle=Math.atan2(value('y',1),value('x',-1));
if(toBits(angle)!=='4002d97c7f3321d2'||order.join(',')!=='y,x')throw new Error('atan2 coercion order');
order.length=0;
if(!Number.isNaN(Math.atan2(value('y',NaN),value('x',1)))||order.join(',')!=='y,x')throw new Error('atan2 NaN coercion');
print('math-bits '+cases.length+' '+order.join(','));
            "#;

#[test]
fn regression_math_binary64_results_and_argument_coercion_match_node() {
    assert_output_in_execution_modes(
        REGRESSION_MATH_BINARY64_RESULTS_AND_ARGUMENT_COERCION_MATCH_NODE_SOURCE,
        &["math-bits 66 y,x"],
    );
}

#[test]
fn regression_atanh_preserves_special_values_and_accurate_sign_symmetry() {
    let source = r#"for(var value of [NaN,Infinity,-Infinity,2,-2,1+Number.EPSILON,-1-Number.EPSILON,undefined])print(Number.isNaN(Math.atanh(value)));
print(Object.is(Math.atanh(0),0));print(Object.is(Math.atanh(-0),-0));print(Math.atanh(1)===Infinity);print(Math.atanh(-1)===-Infinity);
for(var value of [Number.MIN_VALUE,-Number.MIN_VALUE,1e-300,-1e-300,1e-30,-1e-30])print(Object.is(Math.atanh(value),value));
var references=[[-0.9999983310699463,-6.998237084679027],[-0.9999978542327881,-6.87257975132917],[-0.3000025749206543,-0.3095224337886503],[0.00001,0.000010000000000333334],[0.3,0.3095196042031117],[0.9928233623504639,2.8132383539094192]];
for(var pair of references){var actual=Math.atanh(pair[0]);print(Math.abs(actual-pair[1])<=Number.EPSILON*Math.abs(pair[1]));print(Object.is(Math.atanh(-pair[0]),-actual));}
var calls=0,hint;var value={[Symbol.toPrimitive](h){calls++;hint=h;$262.gc();return 0.3;}};var result=Math.atanh(value);print(calls===1 && hint==='number' && Math.abs(result-references[4][1])<=Number.EPSILON);
var reason={};try{Math.atanh({valueOf(){throw reason;}});print(false);}catch(e){print(e===reason);}
for(var value of [1n,Symbol('value')]){try{Math.atanh(value);print(false);}catch(e){print(e instanceof TypeError);}}
var d=Object.getOwnPropertyDescriptor(Math,'atanh');print(Math.atanh.length===1 && Math.atanh.name==='atanh' && d.writable && !d.enumerable && d.configurable);
"#;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let program = compile(source, "atanh.js").unwrap();
        let path = std::env::temp_dir().join(format!("quench-atanh-{}", std::process::id()));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for program in [program, decoded] {
            let host = TestHost::default().with_test262();
            let output = host.clone();
            let mut runtime = Runtime::new(host);
            runtime.execute(&program).unwrap();
            assert_eq!(output.lines().as_slice(), &["true"; 35]);
        }
    }
}

#[test]
fn regression_json_numbers_share_javascript_number_representation() {
    assert_output_in_execution_modes(
        r#"
                print(JSON.stringify([1e20, 2**63, 123456789012345680000]));
                print(JSON.stringify([1e-6, 1e-7, 1e21, 1e300, 1.5e-7, 0.1]));
                print(JSON.stringify([-0, 0, NaN, Infinity, -Infinity]));
                print(JSON.parse('1e400')); print(JSON.parse('-1e400'));
                print(Object.is(JSON.parse('-0'), -0));
                print(Object.is(JSON.parse('-1e-400'), -0));
                JSON.parse('1e400', function (key, value, context) { print(context.source); return value; });
                print(JSON.stringify({n: new Number(2**63)}));
                print(JSON.stringify([0], function (key, value) { return key === '0' ? 1e20 : value; }));
                print(JSON.stringify(JSON.rawJSON('1e400')));
                JSON.parse('{"first":0,"target":-0}', function (key, value, context) {
                    if (key === 'first') this.target = 0;
                    if (key === 'target') print(context.source);
                    return value;
                });
            "#,
        &[
            "[100000000000000000000,9223372036854776000,123456789012345680000]",
            "[0.000001,1e-7,1e+21,1e+300,1.5e-7,0.1]",
            "[0,0,null,null,null]",
            "Infinity",
            "-Infinity",
            "true",
            "true",
            "1e400",
            "{\"n\":9223372036854776000}",
            "[100000000000000000000]",
            "1e400",
            "undefined",
        ],
    );
}

/// JavaScript source for `regression_own_enumeration_survives_collecting_callbacks`.
const REGRESSION_OWN_ENUMERATION_SURVIVES_COLLECTING_CALLBACKS_SOURCE: &str = r#"
            for (var kind of ['values', 'entries']) {
                var events = [];
                var object = {get first() {events.push('first'); return {rank:42};},
                    get second() {$262.gc(); events.push('second'); return 43;}};
                var result = Object[kind](object);
                print(kind === 'values' ? result[0].rank : result[0][1].rank);
                print(kind === 'values' ? result[1] : result[1][1]);
                print(events.join(','));
            }
            for (var kind of ['keys', 'values', 'entries']) {
                var events = [], reads = 0;
                var object = new Proxy({}, {
                    ownKeys() {return ['first','later',Symbol('ignored')];},
                    getOwnPropertyDescriptor(object,key) {
                        events.push('descriptor:' + key); $262.gc();
                        return {value:undefined, enumerable:true, configurable:true, writable:true};
                    },
                    get(object,key) {reads++; events.push('get:' + key); $262.gc(); return {rank:42};}
                });
                var result = Object[kind](object);
                print(result.length);
                print(kind === 'keys' ? result.join(',') : kind === 'values' ? result[0].rank + ',' + result[1].rank : result[0][0] + ':' + result[0][1].rank + ',' + result[1][0] + ':' + result[1][1].rank);
                print(reads); print(events.join(','));
            }
            "#;

#[test]
fn regression_own_enumeration_survives_collecting_callbacks() {
    assert_output_in_execution_modes(
        REGRESSION_OWN_ENUMERATION_SURVIVES_COLLECTING_CALLBACKS_SOURCE,
        &[
            "42",
            "43",
            "first,second",
            "42",
            "43",
            "first,second",
            "2",
            "first,later",
            "0",
            "descriptor:first,descriptor:later",
            "2",
            "42,42",
            "2",
            "descriptor:first,get:first,descriptor:later,get:later",
            "2",
            "first:42,later:42",
            "2",
            "descriptor:first,get:first,descriptor:later,get:later",
        ],
    );
}
