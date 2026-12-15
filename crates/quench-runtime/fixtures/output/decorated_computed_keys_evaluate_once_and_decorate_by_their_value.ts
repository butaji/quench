// tsc's `[_a = k]`: the class evaluates each key once in its own order, and the decoration
// receives the key's value, a symbol included. The expected line is tsc + Node's.
const log: string[] = [];
const dec = (target: any, key: any) => { log.push(typeof target + ":" + String(key)); };
let calls = 0;
const key = (name: string) => { calls++; return name; };
const sym: unique symbol = Symbol("s");
class A { @dec [key("one")]() { return 1; } @dec static [sym]() { return 2; } }
class B { @dec [key("one")]() { return 3; } }
console.log(log.join(","), calls, (new A() as any).one(), A[sym](), (new B() as any).one());
// expect: object:one,function:Symbol(s),object:one 2 1 2 3
