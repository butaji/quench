// Every run of a class makes its own getters: they stay apart, and object shapes do not pile up.
function make(i) {
  class Box {
    get value() { return i; }
    set value(v) { this.last = v + i; }
    twice() { return this.value * 2; }
  }
  return new Box();
}
const kept = [];
for (let i = 0; i < 300; i++) {
  const box = make(i);
  box.value = 1;
  if (box.twice() !== 2 * i || box.last !== i + 1) throw new Error("getter of another class");
  if (i % 50 === 0) kept.push(box);
}
kept.forEach((box, n) => { if (box.value !== n * 50) throw new Error("getter lost"); });
function literal(i) { return {a: 1, get b() { return i; }, c: 3}; }
const first = literal(1), second = literal(2);
if (first.b !== 1 || second.b !== 2 || Object.keys(second).join() !== "a,b,c") throw new Error("getter of another literal");
Object.defineProperty(first, "b", {get() { return 7; }});
if (first.b !== 7 || second.b !== 2 || first.c !== 3) throw new Error("getter not replaced");
console.log("ok");
