const seen = [];
process.on('warning', (w) => seen.push([w.name, w.message, w.code, w.detail, w instanceof Error, w.stack.split('\n')[0]]));
const source = process.emitWarning.toString();
console.log(process.emitWarning.name, process.emitWarning.length, typeof process.emitWarning.prototype, source.slice(0, source.indexOf(')') + 1));
process.emitWarning('one');
process.emitWarning('two', 'CustomType', 'CODE1');
process.emitWarning('three', { type: 'T', code: 'C', detail: 'more' });
process.emitWarning(new Error('four'));
process.emitWarning('five', 'DeprecationWarning', 'DEP0');
function ctor() { process.emitWarning('six', 'X', undefined, ctor); }
ctor();
process.emitWarning('seven', '');
for (const args of [['eight', 5], [5]]) {
  try { process.emitWarning(...args); } catch (e) { console.log(e.code, e.message); }
}
setTimeout(() => console.log(JSON.stringify(seen)), 10);
