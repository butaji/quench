// Compiled code holds the one null there is: a constant built around it must not hold a copy.
function find(list, x) { for (; list !== null; list = list.next) if (list.v === x) return list; return null; }
function none(x) { return x < 0 ? undefined : null; }
function pick(x) { switch (x % 3) { case 0: return null; case 1: return x; } return undefined; }
let list = null;
for (let i = 0; i < 5; i++) list = { v: i, next: list };
let nulls = 0, total = 0;
for (let i = 0; i < 200000; i++) {
  if (find(list, 9) === null) nulls++;
  if (none(i) === null) nulls++;
  if (pick(i) === null) total++;
  if (find(list, 2).v !== 2) throw new Error("not found");
}
if (nulls !== 400000 || total !== 66667) throw new Error("another null: " + nulls + " " + total);
print("js hot null ok");
