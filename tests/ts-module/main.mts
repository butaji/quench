// Module code is compiled like a script's: imports stay live in it, and its functions keep their module's rules.
import Total, { back, box, caught, count, loose, sum, swap, type Body } from "./shelf.mts";
import * as shelf from "./shelf.mts";
export const early: number = 1;
export let turn: number = 0;
function same(got: unknown, want: unknown): void { if (String(got) !== String(want)) throw new Error("got " + got + ", want " + want); }
const read = (): number => box.mass + shelf.box.mass;
const set = (): void => { (shelf as any).count = 1; };
same(caught, "ReferenceError");
const b: Body = { mass: 0.5 }, total = new Total();
let seen: number = 0, refused: number = 0, strict: number = 0, last: number = 0;
for (let i = 0; i < 40000; i++) {
  if (i % 100 === 0) { swap(); turn++; }
  seen += read(); last = total.add(b, 4); strict += loose() ? 1 : 0;
  if (back(2) !== turn) throw new Error("a stale import");
  if (i % 40 === 0) try { set(); } catch { refused++; }
}
same([seen, last, strict, refused, count, shelf.count], [16120000 - 80000 + 80000, 60000, 40000, 1000, 40000, 40000]);
same(typeof import.meta, "object");
console.log("ts module ok");
