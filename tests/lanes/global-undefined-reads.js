// Reads of `undefined` the compiler folds to the value, beside every way the name can be bound.
const out = [];
function plain(x) { return x === undefined; }
function param(undefined) { return undefined; }
function local() { var undefined = 'v'; return undefined; }
function block() { { let undefined = 'b'; return undefined; } }
function viaWith(o) { with (o) { return undefined; } }
function nestedInWith(o) { with (o) { return (function () { return undefined; })(); } }
function viaEval(s) { eval(s); return undefined; }
function innerAfterEval(s) { eval(s); return (() => undefined)(); }
function evalCode() { var undefined = 'e'; return eval('undefined'); }
function closure() { var undefined = 'c'; return () => undefined; }
function moduleVar() { var undefined = 'm'; return [undefined, (() => undefined)()].join(); }
try { (function () { 'use strict'; undefined = 1; })(); } catch (e) { out.push(e.constructor.name); }
for (let i = 0; i < 3000; i++) plain(i & 1 ? undefined : i);
out.push(plain(), param('p'), local(), block(), viaWith({ undefined: 'w' }), nestedInWith({ undefined: 'n' }));
out.push(viaEval('var undefined = "x"'), innerAfterEval('var undefined = "y"'), evalCode(), closure()());
out.push(moduleVar(), typeof undefined, undefined === void 0, globalThis.undefined);
console.log(out.map(String).join(' '));
