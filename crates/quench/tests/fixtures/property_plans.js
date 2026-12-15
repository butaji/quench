// One site sees object, function and array receivers, then an accessor.
// The stored value crosses the narrow representation boundary and returns.
function roundTrip(o, x) {
    o.value = x;
    return o.value;
}
function read(o) {
    return o.child.value + o.offset;
}
const proto = { offset: 1 };
const root = Object.create(proto);
const cells = [{}, function f() {}, []];
let sum = 0;
for (let i = 0; i < 30000; ++i) {
    const cell = cells[i % 3];
    const x = i < 10000 ? 3 : i < 20000 ? 4.5 : 7;
    root.child = cell;
    sum += roundTrip(cell, x);
    if (i === 15000) proto.offset = 5;
    sum += read(root);
}
let gets = 0, sets = 0, saved;
Object.defineProperty(cells[0], 'value', {
    get() { gets++; return saved; },
    set(x) { sets++; saved = x + 1; }
});
root.child = cells[0];
console.log(sum, roundTrip(root.child, 10), read(root), gets, sets);
