console.log(Function.name, Function.length, typeof Function.prototype, Function.prototype());
console.log(Function.prototype.call.length, Function.prototype.apply.length);
console.log(Function("a", "b = 1", "return a + b")(6), new Function("return 3;")());
console.log(Function("return this")() === globalThis, Function("'use strict'; return this")() === undefined);
function outer(localOnly) { return Function("return typeof localOnly")(); }
console.log(outer(3), Function().name);
let order = "";
let p = {toString() {order += "p"; return "x";}};
let body = {toString() {order += "b"; return "return x";}};
console.log(Function(p,body)(42), order);
try { Function("x/*", "*/"); } catch(e) { console.log(e.name); }
try { Function("a) { console.log(0); } //", ""); } catch(e) { console.log(e.name); }
try { Function("} console.log(1); {"); } catch(e) { console.log(e.name); }
try { Function("x","x","'use strict'; return x"); } catch(e) { console.log(e.name); }
console.log(Function.prototype.constructor === Function, Function instanceof Function);
var indirect = Function.prototype.constructor.call(null,"return 35;");
console.log(indirect(), (function(){}).constructor === Function);
console.log(Object.getPrototypeOf(Array)===Function.prototype, Object.getPrototypeOf(Function.prototype)===Object.prototype);
console.log(Object.getPrototypeOf(function(){})===Function.prototype, (function(){return 5}).bind({})());
console.log(Function.prototype instanceof Function, Function.prototype instanceof Object);
function Empty() {}
Empty.prototype = Function.prototype;
var ordinary = new Empty();
console.log(Object.getPrototypeOf(ordinary) === Function.prototype, ordinary instanceof Function);
try { ordinary.bind(); } catch (e) { console.log(e.name); }
