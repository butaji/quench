#!quench
var amount =﻿1;
// end of comment amount += 2;
function separated() { return /* */ 7; }
console.log(amount, separated());
console.log('A\ B', 'C\ D', 'a b' === 'a\u2028b');
console.log('\x41' === 'A', '\u{1F642}' === '🙂', '\377' === '\u00FF');
console.log('\400' === ' 0', '\89', '\101', '\08' === '\x008');
var a = 1, b = 2;
a /* */ ++b;
var c = b
--a;
console.log(a, b, c);
function outer() {
  function inner() { try { return a++, b++, a + b; } finally { ++c; } }
  return inner();
}
console.log(outer(), a, b, c);
try { throw a++, b++, b; } catch (error) { console.log(error, a, b); }
function onNextLine() {
  return
  a++, b;
}
console.log(onNextLine(), a);
