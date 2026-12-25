class Tree {
  leaf(n) {
    return null.fruit + n;
  }
}
const pick = (n) => new Tree().leaf(n);
function walk(n) {
  for (let i = 0; i < 2; i++) pick(n);
}
const lines = (e) => e.stack.split('\n').slice(1).map((l) => l.trim().replace(/file:.*\//, '')).join('; '), same = (a, b) => { if (a !== b) throw new Error(`${a}\nis not\n${b}`); };
try { walk(1); } catch (e) { same(lines(e), 'at leaf (js-stack.mjs:3:5); at pick (js-stack.mjs:6:14); at walk (js-stack.mjs:8:31); at js-stack.mjs:11:7'); }
const later = async () => {
  await 0;
  throw new Error('late');
};
await later().catch((e) => same(lines(e), 'at later (js-stack.mjs:14:3)'));
function Own() { Error.captureStackTrace(this, Own); }
const own = new Own(); same(lines(own), 'at js-stack.mjs:18:1');
console.log('js stack ok');
