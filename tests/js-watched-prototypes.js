// Fast array iteration and regular expressions watch built-in prototypes by their shape: every change must still be seen.
const out = [];
const sum = a => { let s = 0; for (const x of a) s += x; const [p, q] = a; return s + '/' + p + '/' + q + '/' + Math.max(...a); };
const A = [3, 1, 2]; out.push(sum(A), sum(A));
Array.prototype.extra = function () { return this.length; }; out.push(sum(A), A.extra());
Object.prototype.more = 7; out.push(sum(A), A.more, 'x'.more); delete Object.prototype.more; out.push(sum(A), String(A.more));
const it = Array.prototype[Symbol.iterator];
Array.prototype[Symbol.iterator] = function* () { yield 10; yield 20; }; out.push(sum(A));
Array.prototype[Symbol.iterator] = it; out.push(sum(A));
const AI = Object.getPrototypeOf([][Symbol.iterator]()), next = AI.next; let calls = 0;
AI.next = function () { calls++; return next.call(this); }; out.push(sum(A), calls > 0); AI.next = next; calls = 0; out.push(sum(A), calls);
AI.return = function () { calls++; return {}; }; for (const x of A) break; out.push(calls); delete AI.return; for (const x of A) break; out.push(calls);
Object.defineProperty(Array.prototype, 'len2', { get() { return this.length * 2; }, configurable: true }); out.push(A.len2, sum(A)); delete Array.prototype.extra; delete Array.prototype.len2; out.push(sum(A), typeof A.extra);
const push = Array.prototype.push; for (let r = 0; r < 3; r++) { const b = []; for (let i = 0; i < 3000; i++) b.push(i); out.push(b.length); Array.prototype.push = r ? push : function (x) { this[this.length] = x; this[this.length] = x; }; }
const re = /b(.)/g, T = 'abcabdabe'; out.push(T.replace(re, '[$1]')); const exec = RegExp.prototype.exec;
RegExp.prototype.exec = function (s) { const m = exec.call(this, s); if (m) m[1] = 'Z'; return m; }; out.push(T.replace(re, '[$1]')); RegExp.prototype.exec = exec; out.push(T.replace(re, '[$1]'));
RegExp.prototype.own = 1; out.push(T.split(/b/).join('-'), T.match(re).length);
const cca = String.prototype.charCodeAt; let n = 0; const code = s => s.charCodeAt(1); for (let i = 0; i < 20000; i++) n += code('ab'); String.prototype.charCodeAt = () => 1; n += code('ab'); String.prototype.charCodeAt = cca; n += code('ab') + code(new String('ab')) + code({ charCodeAt: () => 5 }); out.push(n);
const m = v => v.toString(); for (const v of ['s', 5, true, 'joined ' + n, 1.5, [1, 2], { toString: () => 'o' }, 10n]) out.push(m(v)); try { m(null); } catch (e) { out.push(e.constructor.name); }
Object.freeze(Array.prototype); out.push(sum(A), Object.isFrozen(Array.prototype));
console.log(out.join(' '));
