function first(x) { return x + 1; }
function second(x) { return x + 10; }
var current = first;
function keep() {}
function replace() { current = second; }
function restore() { current = first; throw 3; }

function invoke(callback, x) {
    const saved = current;
    let copy = saved;
    try {
        callback();
    } catch (delta) {
        x += delta;
    }
    return copy(x);
}

let sum = 0;
for (let i = 0; i < 12000; ++i) sum += invoke(keep, i);
const before = invoke(replace, 1);
for (let i = 0; i < 12000; ++i) sum += invoke(keep, i);
console.log(sum, before, invoke(restore, 1), invoke(keep, 1));
