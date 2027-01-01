// A concise body takes one assignment expression, including a nested arrow.
var square = x => x * x, shift = n => x => ({answer: x + n});
var choose = ok => ok ? square : shift(1);
console.log(choose(true)(5), choose(false)(2).answer, (() => 4)());
console.log(((a, b,) => a + b)(3, 7));
console.log(((a,b,c,d,e,f,g,h) => a+b+c+d+e+f+g+h)(1,2,3,4,5,6,7,8));
var factorial = n => n ? n * factorial(n - 1) : 1;
console.log(factorial(6));

// Lexical receiver and arguments survive return, rebinding, and nested arrows.
function source(x) {
    var args = arguments;
    return () => {
        var inside = after();
        function after() { return 4; }
        return y => this.v + arguments[1] + x + y + inside + (args === arguments ? 1 : 0);
    };
}
var fn = source.call({v: 30}, 8, 4);
console.log(fn.call({v: 0})(7), typeof inside, typeof after);
function strict() { 'use strict'; return () => this; }
function loose() { return () => this; }
console.log(strict()() === undefined, loose()() === globalThis);
console.log((arguments => arguments + 1)(4));
function later(a) { var read = () => a + y; var y = 3; a += 7; return read; }
console.log(later(5)());

// Having a prototype property and being a constructor are independent.
function Normal() {}
var called = 0, side = 0, arrow = () => { called++; };
console.log(typeof arrow.prototype, typeof Normal.prototype, new Normal() instanceof Normal);
arrow.prototype = {};
try { new arrow(side = 1); }
catch (e) { console.log(e instanceof TypeError, side, called); }
