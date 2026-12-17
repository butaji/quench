"use strict";

function assign(target, next) {
  const before = target.value;
  target.value = next;
  return before;
}

function repeat(target, next, count) {
  let prev;
  for (let i = 0; i < count; ++i) prev = assign(target, next);
  return prev;
}

const box = {value: 1.5, other: 3};
let total = 0;
for (let i = 0; i < 120; ++i) total += repeat(box, i, 5000);
for (let i = 0; i < 120; ++i) total += repeat(box, (i & 7) + 0.5, 5000);
console.log(total, box.value);
gc();

// Widen the same slot, then leave the last reference on the old receiver.
function widen(target) {
  for (const next of [0, -2147483648, 2147483647, 1.5, -0, NaN, Infinity,
                      true, null, undefined, "word", {id: 56}]) {
    const prev = target.value;
    if (!Object.is(assign(target, next), prev) || !Object.is(target.value, next)) throw Error("store");
    if (!Object.is(repeat(target, next, 4096), next) || !Object.is(target.value, next)) throw Error("loop");
  }
}

widen(box);
gc();
console.log(box.value.id, box.other);
