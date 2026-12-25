function r(){ return Q } 
var out=[]; function t(){ try { return r() } catch(e){ return e.name } }
out.push(t()); globalThis.Q=1; out.push(t(),t()); globalThis.Q=2; out.push(t()); delete globalThis.Q; out.push(t());
Object.defineProperty(globalThis,'Q',{get:function(){return 7},configurable:true}); out.push(t(),t());
Object.defineProperty(globalThis,'Q',{value:9,configurable:true,writable:true}); out.push(t(),t());
(0,eval)('var Q2=1'); (0,eval)('Q=5'); out.push(t());
if (out.join() !== "ReferenceError,1,1,2,ReferenceError,7,7,9,9,5") throw new Error(out.join());
function m(){ return Math } m(); m(); if (m() !== Math) throw 1;
console.log("js global reads ok");
