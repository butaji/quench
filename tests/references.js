var visible = 1, another = 2;
let hidden = 3, hidden2 = 4;
function see(){return hidden + hidden2;}
console.log(globalThis.visible, this.another, see(), globalThis.hidden, globalThis.hidden2);
try { dynamic; } catch (e) { console.log(e.name); }
dynamic = undefined;
console.log(dynamic, typeof dynamic);
dynamic = 42;
console.log(dynamic, typeof dynamic);
console.log(delete dynamic);
try { dynamic; } catch (e) { console.log(e.name); }
function strictWrite() { "use strict"; unknown = 1; }
try { strictWrite(); } catch(e) { console.log(e.name); }
console.log(typeof unknown);
function loose() { return this===globalThis; }
function tight() { "use strict"; return this===globalThis; }
function strictCaller(){ "use strict"; return loose.call(null); }
function nested() { "use strict"; function inner(){return this===globalThis;} return inner.call(null); }
console.log(loose(), loose.call(null), loose.apply(undefined, []), loose.call({}), strictCaller());
console.log(tight(), tight.call(null), tight.apply(undefined, []), tight.call(globalThis), nested());
