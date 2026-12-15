function inner() { return inner.caller; }
function outer() { return inner(); }
print(inner() === null); print(outer() === outer);
function throughCall() { return inner.call(null); }
function throughApply() { return inner.apply(null, []); }
function throughReflect() { return Reflect.apply(inner, null, []); }
var bound = inner.bind(null);
function throughBound() { return bound(); }
print(throughCall() === throughCall); print(throughApply() === throughApply);
print(throughReflect() === throughReflect); print(throughBound() === throughBound);
print([0].map(inner)[0] === null);
print(Array.from([0], inner)[0] === null);
function strictOuter() { 'use strict'; var answer=inner(); return answer; }
print(strictOuter() === null);
function direct() { return eval('inner()'); }
function nestedEval() { return eval('eval("inner()")'); }
print(direct() === direct); print(nestedEval() === nestedEval);
function recursive(n) { if(n) return recursive(n-1); return recursive.caller; }
print(recursive(2) === recursive);
var functions=[];
for(var i=0;i<2;i++) functions.push(function same() { return inner(); });
for(var f of functions) { $262.gc(); print(f() === f); }
print(inner.caller === null);
function getterOuter() { return {get value() { return inner(); }}.value; }
print(typeof getterOuter() === 'function');
function nestedNative() { return [0].map(function callback() { return inner(); })[0]; }
print(nestedNative().name === 'callback');
function throwsThenCalls() { try {[0].map(function(){throw 7;});}catch(e){} return inner(); }
print(throwsThenCalls() === throwsThenCalls);

// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
