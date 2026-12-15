//! Embedding API regressions: iterators.

use super::*;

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
    assert_output_in_program_forms(source, "destructuring-live-parameters.js", &["true"; 8]);
}

