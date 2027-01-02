// The stack of an error begins with what the error says; it can be written and is no name that a loop finds.
const e = new TypeError('bad');
console.log(typeof e.stack, e.stack.split('\n')[0], Object.keys(e).length, 'stack' in e);
e.stack = 'mine'; console.log(e.stack, Object.keys(e).length);
class Own extends Error { constructor(m) { super(m); this.name = 'Own' } }
console.log(new Own('x').stack.includes('x'), new Own('x') instanceof Own);
try { null.x } catch (e) { console.log(e.stack.startsWith('TypeError: ')) }
const o = {}; Error.captureStackTrace(o); console.log(typeof o.stack, Object.keys(o).length);
const p = { stack: [1, 2] }; p.stack.push(3); console.log(p.stack.length, ({}).stack);
