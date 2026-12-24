// Types choose how numbers are kept, never what a program says: annotations that lie, aliases, scopes and edges,
// first interpreted and then, round after round, compiled.
interface Shape { side: number; scale?: number; tags: number[]; label: string }
type Pair = { left: number; right: number; name: string };
enum Color { Red, Green = 5, Blue, Text = "t" }
const enum Bits { A = 1 << 0, B = 1 << 1 }

let lines: string[] = [];
const say = (...xs: any[]) => lines.push(xs.map((x) => (Object.is(x, -0) ? "-0" : typeof x === "bigint" ? x + "n" : typeof x === "string" ? JSON.stringify(x) : String(x))).join(" "));

function mixed(a: number, b: number): number { let r: number = a * 1.5; r = r / b; r += a; return r - b; }

function big(a: number): any { let r: number = 0.5; r = a; r *= a; return r; }

function join(a: number, b: number): any { let r: number = 0.5; r = a; return r + b; }

function whole(a: number): any { const h: number = a / 2, keys: any = {}; keys[h] = 1; return [h, Object.keys(keys)[0], [10, 20, 30][h], h === 2, String(h), JSON.stringify({ h }), h | 0, h % 2, 1 / (h - 2)]; }

function zero(a: number): any { let z: number = -a / 1; const n = -z; return [z, n, Object.is(z, -0), z === 0, 1 / z, z < 0, z <= 0]; }

function edges(a: number): any { let x: number = a / 1; x += 1; return [x, x === a, x > a, x >= a, x !== a]; }

function captured(a: number): any { let total: number = a / 4; const add = (n: number) => { total += n; return total; }; add(1); add(0.25); return [total, eval("total * 4"), eval("total = 3; total"), total]; }

function aliased(a: number): any { a = a / 2; const seen = arguments[0]; arguments[0] = 9; return [a, seen, arguments.length]; }
function viaEval(a: number): any { a = a / 2; return eval("arguments[0]"); }
function defaults(a: number, b = 1): any { a = a / 2; return [a, b, [5, 6, 7][a]]; }
function hoisted(a: number): any { a = a * 0.5; var a: number; { function a() {} } return typeof a; }

function dead(): any { try { const y = x * 2; let x: number = 1.5; return y; } catch (e) { return (e as Error).name; } }
function fixed(): any { const x: number = 1.5; try { (x as any) += 1; } catch (e) { return [x, (e as Error).name]; } }

function loops(n: number): any { const fs: (() => number)[] = []; for (let t: number = 0.5; t < n; t += 1) fs.push(() => t * 2); return fs.map((f) => f()); }
function* steps(a: number): any { let x: number = a / 2; while (x > 0.5) { yield x; x /= 2; } }
async function later(a: number): Promise<any> { let x: number = a / 2; x += await x; return x; }

class Point { z: number; readonly tags: number[] = [1, 2]; constructor(public x: number, protected y: number = 2) { this.z = x / 2; } get size(): number { return Math.sqrt(this.x * this.x + this.y * this.y); } grow(by: number): this { const k = this.x * by; this.x = k; return this; } }

function shaped(s: Shape, q: Pair): any { const area = s.side * s.side, half = area / 2; let sum: number = 0; for (let i = 0; i < s.tags.length; i++) sum += s.tags[i] * 0.5; return [area, half, sum, q.left - q.right, s.label + area]; }
function swapped(a: number, b: number): any { let t: number = a / 3; [a, b] = [b, a]; ({ t } = { t: "s" as any }); return [a, b, t]; }
let top: number = 7 / 2; top *= 2;
function vars(a: number): any { var v = a * 1.5, w: number = v / 3; v += 0.5; var a: number = v + 1; return [v, w, a, [9, 8, 7, 6][w]]; }
function evaled(a: number): any { a = a * 0.5; eval("function a() {}"); return typeof a; }
function round(): string {
  lines = [];
  say(mixed(2, 4), mixed("3" as any, 2), mixed(undefined as any, 2), mixed(null as any, 2), mixed({ valueOf: () => 7 } as any, 2));
  say(big(3n as any), big(4), big("x" as any));
  try { (function (a: number) { let r: number = 0.5; r = a * r; return r; })(3n as any); } catch (e) { say((e as Error).name); }
  say(join("a" as any, 1), join(1, "b" as any), join(1, 2), typeof join(1, 2));
  say(...whole(4)); say(...whole(5)); say(...whole(-0));
  say(...zero(0)); say(...zero(NaN));
  say(...edges(9007199254740991)); say(...edges(1e308)); say(...edges(NaN)); say(...edges(Infinity)); say(...edges(2147483647));
  say(...captured(3));
  say(...aliased(8));
  say(viaEval(8), viaEval(7));
  say(...defaults(4)); say(...defaults(2, 3));
  say(hoisted(3));
  say(dead()); say(...fixed());
  say(...loops(3));
  say(...steps(16));
  const p = new Point(3, 4);
  say(p.size, p.grow(1.5).x, Object.keys(p).join(), JSON.stringify(p));
  say(...shaped({ side: 3, tags: [1, 2, 3], label: "l" }, { left: 1, right: 2, name: "n" }));
  say(...shaped({ side: "3", tags: ["1", undefined], label: 1 } as any, { left: "a" } as any));
  say(Color.Red, Color.Blue, Color[6], Color.Text, Bits.A | Bits.B);
  say(...swapped(1, 2.5));
  say(top, [0, 1, 2, 3, 4, 5, 6, 70][top], (globalThis as any).top);
  say(...vars(2));
  say(evaled(1));
  return lines.join("\n");
}
const first = round();
for (let start = Date.now(), n = 0; n < 300 || Date.now() - start < 1500; n++) if (round() !== first) throw new Error("compiled code answers " + lines.join("\n"));
console.log(first);
later(5).then((v) => console.log("later " + v));
