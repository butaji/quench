// charAt, charCodeAt and fromCharCode have a short way for plain text: every other receiver and argument must give the same.
const out = [], show = v => typeof v === 'number' ? String(v) : JSON.stringify(v);
const texts = ['', 'a', 'hello', 'h\u00e9llo', '\u{1F600}x', 'ab' + 'cd'.repeat(20), new String('box'), 12345, true, ['p', 'q'], { toString: () => 'obj' }];
const at = [0, 1, 4, 5, -1, -0, 1.5, NaN, Infinity, -Infinity, undefined, null, '1', '', true, 2 ** 31, 2 ** 53, { valueOf: () => 2 }];
for (const t of texts) for (const k of at) out.push(show(String.prototype.charAt.call(t, k)), show(String.prototype.charCodeAt.call(t, k)));
out.push(show('abc'.charAt()), show('abc'.charCodeAt()), show(String.prototype.charAt.length), String.prototype.charCodeAt.name, String.fromCharCode.length);
for (const c of [0, 65, 127, 128, 255, 256, 0xd800, 65535, 65536, 65601, -1, -65471, 65.9, NaN, Infinity, '66', undefined, null, true, { valueOf: () => 67 }]) out.push(show(String.fromCharCode(c)));
out.push(show(String.fromCharCode()), show(String.fromCharCode(72, 105)), show(String.fromCharCode(0xd83d, 0xde00)), show([104, 105].map(c => String.fromCharCode(c)).join('')));
for (const f of ['charAt', 'charCodeAt']) for (const v of [null, undefined]) try { String.prototype[f].call(v, 0); } catch (e) { out.push(e.constructor.name); }
try { 'a'.charAt(Symbol()); } catch (e) { out.push(e.constructor.name); } try { String.fromCharCode(1n); } catch (e) { out.push(e.constructor.name); }
let n = 0; for (let i = 0; i < 30000; i++) { const s = i % 3 ? 'plain' : 'pl\u00e4in'; n = (n * 31 + s.charCodeAt(i % 7 - 1 | 0) + s.charAt(i % 6).length + String.fromCharCode(90 + i % 60).length) % 1000003 || 0; } out.push(n);
console.log(out.join(' '));
