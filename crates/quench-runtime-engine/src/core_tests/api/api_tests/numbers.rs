//! Embedding API regressions: numbers.

use super::*;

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
    assert_output_in_program_forms(source, "atanh.js", &["true"; 35]);
}

