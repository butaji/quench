// forms: Specialized
// One text evaluated from two callers shares no caller identity: each sees its own
// variables and its stack names its own eval origin.

const text = "x + new Error('e').stack.length * 0";
function first() { let x = 1; return eval(text); }
function second() { let x = 10; return eval(text); }
const origin = (f) => { const m = eval("new Error('e').stack"); return m; };
function e1() { return eval("new Error('e').stack"); }
function e2() { return eval("new Error('e').stack"); }
const at = (stack) => /eval at (\w+)/.exec(stack)[1];
print([first(), second(), first(), at(e1()), at(e2()), at(e1())].join());
// expect: 1,10,1,e1,e2,e1
