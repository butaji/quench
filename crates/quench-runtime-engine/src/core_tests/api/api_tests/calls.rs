//! Embedding API regressions: calls.

use super::*;

const FUNCTION_ARGUMENTS_RESIDUAL_SOURCE: &str = r#"function plain(a,b) {
  var first=plain.arguments, second=plain.arguments;
  print(first !== second); print(first.length === 4); print(first[0] === 7); print(first[1] === undefined); print(first[2] === 9); print(first[3] === 11);
  print(first.callee === plain); print(Object.prototype.toString.call(first) === '[object Arguments]'); print(Object.getPrototypeOf(first) === Object.prototype);
  print(Reflect.ownKeys(first).map(String).join(',') === '0,1,2,3,length,callee,Symbol(Symbol.iterator)');
  first[0]=17; delete first[2]; first.length=0;
  print(second[0] === 7); print(second[2] === 9); print(plain.arguments[0] === 7); print(a === 7);
  a=19; arguments[1]=23; arguments=null; $262.gc();
  print(plain.arguments[0] === 7); print(plain.arguments[1] === undefined); print(plain.arguments.length === 4);
}
print(plain.arguments === null); plain(7,undefined,9,11); print(plain.arguments === null);
function defaults(a=7) { var snapshot=defaults.arguments; print(snapshot.length === 2); print(snapshot[0] === undefined); print(snapshot[1] === 19); try {snapshot.callee;print(false);}catch(e){print(e instanceof TypeError);} }
defaults(undefined,19);
function rest(...values) { var snapshot=rest.arguments; print(snapshot[0] === 1); print(snapshot.length === 3); try {snapshot.callee;print(false);}catch(e){print(e instanceof TypeError);} }
rest(1,2,3);
function pattern({value}) { var snapshot=pattern.arguments; print(snapshot[0].value === 31); try {snapshot.callee;print(false);}catch(e){print(e instanceof TypeError);} }
pattern({value:31});
function recursive(n) { if(n) { recursive(n-1); print(recursive.arguments[0] === n); } else print(recursive.arguments[0] === 0); }
recursive(2);
function collecting(a) { a=null; arguments=null; $262.gc(); print(collecting.arguments[0].token === 37); }
collecting({token:37});
function constructor(a) { a=null; arguments=null; $262.gc(); print(constructor.arguments[0].token === 41); }
new constructor({token:41});
function arithmetic(a) { return a + 1; }
print(arithmetic({valueOf(){print(arithmetic.arguments[0] === this);return 43;}}) === 44);
var functions=[];
for(var index=0;index<2;index++) functions.push(function self(expected){print(self.arguments.callee === expected);});
for(var f of functions) f(f);
function shadow(arguments) { print(shadow.arguments[0] === 47); }
shadow(47);
"#;

#[test]
fn regression_function_arguments_retain_original_values_after_residual_round_trip() {
    assert_output_in_program_forms(
        FUNCTION_ARGUMENTS_RESIDUAL_SOURCE,
        "function-arguments.js",
        &["true"; 38],
    );
}

