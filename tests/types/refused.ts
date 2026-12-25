// Each line marked "refused" must be refused, and no other: what TypeScript lets through, or could, and what then breaks at run time.
type Animal = { name: string };
type Dog = { name: string; bark: string };
type Shape = { kind: "circle"; r: number } | { kind: "square"; side: number };
type Maybe = { a: number; b?: string };
declare const magic: number; // refused

function basics(n: number, s: string, u: unknown): void {
  const a: string = n; // refused
  const b = s - 1; // refused
  const c = u.length; // refused
  const d = s.missing; // refused
  const e = n(); // refused
  const f = n == 1; // refused
  s.charAt("0"); // refused
  s.charAt(); // refused
  s.charAt(0, 1); // refused
  nowhere(1); // refused
}
function untyped(x: any): void {} // refused
function claims(u: unknown, s: string | undefined): void {
  const a = u as string; // refused
  const b: string = s!; // refused
}
function mutableArrays(dogs: Dog[]): void {
  const animals: Animal[] = dogs; // refused
  const ok: readonly Animal[] = dogs;
}
function mutableFields(box: { of: Dog }): void {
  const wide: { of: Animal } = box; // refused
  const ok: { readonly of: Animal } = box;
}
function throughReadonly(box: { readonly of: number }): void {
  const open: { of: number } = box; // refused
  box.of = 2; // refused
}
function lostField(): void {
  const both = { a: 1, b: 2 };
  const one: { a: number } = both;
  const wrong: Maybe = one; // refused
  const right: Maybe = { a: 1 };
}
function indexed(xs: number[], r: Record<string, number>, k: string): void {
  const a: number = xs[0]; // refused
  const b: number | undefined = xs[0];
  const c = r[k]; // refused
  xs[5] = 1; // refused
  r[k] = 1;
}
function parameters(): void {
  const dog = (d: Dog): string => d.bark.trim();
  const any: (a: Animal) => string = dog; // refused
  const twice = (n?: number): number => (n ?? 0) * 2;
  const none: () => number = twice; // refused
  const wrapped: () => number = () => twice();
}
function detached(s: string, m: Map<string, number>): void {
  const up = s.toUpperCase; // refused
  const { get } = m; // refused
  const ok = (): string => s.toUpperCase();
}
function reassigned(start: string | undefined): void {
  let x: string | undefined = start;
  if (x !== undefined) {
    x = undefined;
    x.trim(); // refused
  }
}
function changedField(o: { x: string | undefined }, change: () => void): void {
  if (o.x !== undefined) {
    change();
    o.x.trim(); // refused
  }
}
const isText = (v: unknown): v is string => typeof v === "number"; // refused
const isLong = (v: string | number): v is string => typeof v === "string" && v.length > 3; // refused
const isWord = (v: unknown): v is string => typeof v === "string";
function falls(n: number): string { // refused
  if (n > 1) return "x";
}
function wrongReturn(n: number): string {
  return n; // refused
}
function shadowed<T>(x: T): void {
  function inner<T>(y: T): T {
    return x; // refused
  }
  inner(1);
}
function invents<T>(): T {
  return 1; // refused
}
function bounded<T extends { id: number }>(x: T): number {
  return x.id;
}
bounded({ name: "x" }); // refused
bounded({ id: 1 });
function area(s: Shape): number {
  const wrong = s.r; // refused
  return s.kind === "circle" ? s.r * s.r : s.side * s.side;
}
function circle(s: Shape): number {
  return s.kind === "square" ? s.r : 0; // refused
}
function inherited(o: { toString?: number }): void {
  const n = o.toString; // refused
}
function spreads(o: { a: number }): void {
  const wrong: { b: string; a: number } = { b: "x", ...o }; // refused
  const right: { b: string; a: number } = { ...o, b: "x" };
}
function zero(n: 0 | 1): void {
  const x = -0;
  const s: "never" = x; // refused
}
function names(o: { a: number }): void {
  for (const k in o) k.trim(); // refused
  const vs: (readonly [string, number])[] = Object.entries(o); // refused
  const us = Object.entries(o).map(([k, v]) => v);
}
function json(text: string, o: object): void {
  const parsed: { a: number } = JSON.parse(text); // refused
  const s: string = JSON.stringify(o); // refused
}
function caught(): void {
  try {
    basics(1, "", 2);
  } catch (e) {
    e.message; // refused
  }
}
const loop = () => loop(); // refused
type Circle = Circle | string; // refused
const counted: [number, string] = [1]; // refused
const pairs = new Map([["a", 1]]);
const got: number = pairs.get("a"); // refused
class Old {}
export let shared = 1; // refused
function mutableMaps(dogs: Map<string, Dog>, kept: Set<Dog>): void {
  const wide: Map<string, Animal> = dogs; // refused
  const wider: Set<Animal> = kept; // refused
  const ok: ReadonlyMap<string, Animal> = dogs;
}
function eitherField(o: { a: number } | { a: string }): void {
  o.a = 1; // refused
}
function lostOptional(o: { a?: string }): void {
  const n: { a: number } = { a: 1, ...o }; // refused
  const s: string = o.a; // refused
  const { a = "x" } = o;
  a.trim();
}
function maybeText(yes: boolean, n: number, s: string): void {
  const a: string = yes && s; // refused
  const b: string = n && s; // refused
  const c: number = n || s; // refused
  const d: string = s || "x";
}
function nullObject(v: object | null | string): void {
  if (typeof v === "object") {
    const o: object = v; // refused
  } else v.trim();
}
function voids(run: () => void): void {
  const a: undefined = run(); // refused
  const b: string = run(); // refused
}
function negated(v: string | number): void {
  if (!isWord(v)) v.toFixed(); else v.trim();
  if (isWord(v)) v.toFixed(); // refused
}
function frozen(xs: readonly number[], t: readonly [number, string], u: [number, string]): void {
  xs.push(1); // refused
  const a: number[] = xs; // refused
  const b: [number, string] = t; // refused
  const c: (number | string)[] = u; // refused
  t[2]; // refused
  u[0] = 1; // refused
  const d: string = t[0]; // refused
}
function later(start: string | undefined): () => string {
  let x = start;
  if (x === undefined) x = "a";
  return () => x; // refused
}
function hoisted(start: string | undefined): void {
  const x = start;
  if (x === undefined) return;
  function use(): string {
    return x; // refused
  }
  use();
}
function calls(f: ((n: number) => string) | undefined, g: <T>(x: T) => T): void {
  f(1); // refused
  f?.(1).trim();
  const a: string = f?.(1); // refused
  const b: (x: number) => string = g; // refused
  const c: (x: number) => number = g;
}
function chained(o: { in?: { s: string } }): void {
  o.in.s; // refused
  const a: string = o.in?.s; // refused
  const b: string = o.in?.s ?? "x";
  const c: string = o.in?.s.trim(); // refused
}
function invariant(f: (xs: Animal[]) => void, dogs: Dog[]): void {
  f(dogs); // refused
  const takes: (xs: Dog[]) => void = f; // refused
}
function sorted(xs: string[]): void {
  xs.sort((a, b) => a); // refused
  xs.reduce((n, x) => n + x, 0);
  xs.map((x) => x.length).push("x"); // refused
  xs.filter((x) => x.length > 1).map((x) => x.nope); // refused
}
function widened(): void {
  let n = 1;
  n = 2;
  n = "x"; // refused
  const o = { a: 1 };
  o.a = 2;
  o.a = "x"; // refused
  o.b = 1; // refused
}
function written(o: { [k: string]: { a: number } }, k: string): void {
  o[k] = { a: 1 }; // refused
}
function keys(o: Dog, k: keyof Animal): void {
  const a: string = o[k];
  const b: Dog["bark"] = 1; // refused
  const p: Pick<Dog, "bark"> = { name: "x" }; // refused
  const q: Omit<Dog, "bark"> = { name: "x" };
}
function unknownError(): never { // refused
}
interface Mine extends Dog { // refused
  bark: number;
}
let early: string;
const twiceNamed = (o: { m(): string }): (() => string) => o.m; // refused
const template = (o: object): string => `${o}`; // refused
const added = (o: object): string => "" + o; // refused
const compared = (a: string, b: number): boolean => a < b; // refused
const flagged: { ok: true } = { ok: false }; // refused
const missed = (k: "a" | "b"): number => { switch (k) { case "a": return 1; } }; // refused
const broken = (k: "a" | "b"): number => { switch (k) { case "a": if (k === "a") break; return 1; case "b": return 2; } }; // refused
const fallen = (s: { k: "a"; n: number } | { k: "b"; t: string }): string => { switch (s.k) { case "a": s.n; case "b": return s.t; } }; // refused
const labeled = (): number => { out: { break out; } }; // refused
const shared = (k: number): void => { switch (k) { case 1: const n = 1; } }; // refused
const wrongLater = async (): Promise<number> => "x"; // refused
const notLater = async (): number => 1; // refused
const same = <T>(x: T): T => x;
const hidden = same(Promise.resolve(1)); // refused
const thenable = { then: () => 1 }; // refused
const disguised: object = Promise.resolve(1); // refused
const chained: Promise<string> = Promise.resolve(1).then((v) => v + 1); // refused
function* wrongItem(): Generator<number> { yield "x"; } // refused
function* wrongEnd(): Generator<number> { return 4; } // refused
function* sent(): Generator<number> { const s: string = yield 1; } // refused
let num = 1;
let str = "x";
[num, str] = [str, num]; // refused
const { gone, ...others } = { gone: 1, kept: 2 };
const missing = others.gone; // refused
const maybeHas = (q: { p: number } | { r: string }): number => "p" in q ? q.p : 1; // refused
let nothing: number | undefined;
nothing ??= "x"; // refused
let moved: string | number = "a";
const unpacked = (): string => { if (typeof moved === "string") { [moved] = [1]; return moved; } return ""; }; // refused
const asked = async (x: unknown) => typeof x === "string";
const claimed = (u: unknown): string => asked(u) ? u : ""; // refused
class Kind1 { x: number; } console.log(new Kind1()); // refused
class Kind3 { x: number; constructor() { this.m(); this.x = 1; } m(): number { return this.x; } } console.log(new Kind3()); // refused
class Kind5 { a: number = this.b; b: number = 1; } console.log(new Kind5()); // refused
class Kind6 { private x = 1; } console.log(new Kind6().x); // refused
class Kind7 { protected x = 1; } console.log(new Kind7().x); // refused
class Kind8 { #x = 1; is(o: Kind8): boolean { return o.#x === 1; } } const o8: Kind8 = { is: (o: Kind8): boolean => true }; console.log(o8); // refused
class Kind9 { readonly x: number = 1; m(): void { this.x = 2; } } console.log(new Kind9()); // refused
class Kind10 { m(): number { return 1; } } class Next10 extends Kind10 { m(): string { return "x"; } } console.log(new Next10()); // refused
class Kind11 { x: number | string = 1; } class Next11 extends Kind11 { x: number = 1; } console.log(new Next11()); // refused
class Kind12 { m(): number { return 1; } } const f12 = new Kind12().m; console.log(f12()); // refused
class Kind14 { constructor(x: number) { console.log(x); } } class Next14 extends Kind14 { constructor() { super("x"); } } console.log(new Next14()); // refused
class Kind15 { x = 1; } class Next15 extends Kind15 { y: number; constructor() { super(); console.log(this.y); this.y = 2; } } console.log(new Next15()); // refused
class Kind17<T> { v: T; constructor(v: T) { this.v = v; } } const a17: Kind17<string> = new Kind17<number>(1); console.log(a17); // refused
class Kind18<T> { v: T; constructor(v: T) { this.v = v; } } const a18: Kind18<number | string> = new Kind18<number>(1); console.log(a18); // refused
class Kind19 { x: number = 1; m(): () => number { return function () { return this.x; }; } } console.log(new Kind19().m()); // refused
class Kind20 { static a: number = Kind20.b; static b: number = 1; } console.log(Kind20.a); // refused
class Kind21 { get g(): number { return 1; } } const a21 = new Kind21(); a21.g = 2; console.log(a21); // refused
class Kind22 { get g(): number { return 1; } } const o22 = { ...new Kind22() }; console.log(o22); // refused
class Kind23 { x!: number; } console.log(new Kind23().x); // refused
class Kind24 { constructor() { return; } x: number = 1; } console.log(new Kind24()); // refused
class Kind25 { a: number = 1; } class Next25 { b: number = 1; } const f25 = (x: Kind25 | Next25): number => { if (x instanceof Kind25) return 1; return x.b; }; console.log(f25(new Kind25())); // refused
class Kind26 { private x = 1; } class Next26 extends Kind26 { x = "s"; } console.log(new Next26()); // refused
class Kind27 { x: number; constructor() { const f27 = (): number => this.x; console.log(f()); this.x = 1; } } console.log(new Kind27()); // refused
class Kind28 { then(): number { return 1; } } console.log(new Kind28()); // refused
class Kind30 { x: number = 1; constructor(public x: string) { } } console.log(new Kind30("q")); // refused
class Kind32 { constructor(x: number) { console.log(x); } } class Next32 extends Kind32 { } console.log(new Next32()); // refused
enum Cx1 { A, B } const c_1: Cx1 = 7; // refused
enum Cx2 { A, B } const s_2: string = Cx2.A; // refused
enum Cx3 { A, B } const f_3 = (c: Cx3): number => { switch (c) { case Cx3.A: return 1; } }; // refused
enum Cx4 { A = "a", B = "b" } const c_4: Cx4.A = "b"; // refused
function f_5(a: number): number; function f_5(a: string): string; function f_5(a: number | string): number | string { return "x"; } // refused
function f_6(a: number): number; function f_6(a: number | string): number { return typeof a === "number" ? a : 1; } console.log(f_6("x")); // refused
function f_7(a: number): number; function f_7(a: number, b: number): number; function f_7(a: number, b?: number): number { return a + b; } // refused
function g8(a: number): number // refused
function is_9(x: unknown): asserts x is string { if (typeof x === "number") throw new Error("no"); } // refused
function is_10(x: unknown): asserts x is string { if (typeof x === "number") return; if (typeof x !== "string") throw new Error("no"); } // refused
const guard_11 = (x: unknown): x is string => typeof x === "string"; const sure_11: (x: unknown) => asserts x is string = guard_11; // refused
type Mx12<T> = { [K in keyof T]?: T[K] }; const m_12: Mx12<{ a: number }> = {}; const n_12: number = m_12.a; // refused
type Rx13<T> = { readonly [K in keyof T]: T[K] }; const m_13: Rx13<{ a: number }> = { a: 1 }; m_13.a = 2; // refused
type Ex14<T> = T extends readonly (infer U)[] ? U : never; const e_14: Ex14<number[]> = "x"; // refused
abstract class Ax15 { abstract m(): number; } console.log(new Ax15()); // refused
abstract class Ax16 { abstract m(): number; } class Bx16 extends Ax16 { } console.log(new Bx16()); // refused
abstract class Ax17 { abstract m(): number; } class Bx17 extends Ax17 { m(): string { return ""; } } console.log(new Bx17()); // refused
abstract class Ax18 { abstract m(): number; } class Bx18 extends Ax18 { m(): number { return super.m(); } } console.log(new Bx18()); // refused
class Set1 { set f(v: number) { console.log(v); } } console.log(new Set1()); // refused
class Set2 { get f(): number { return 1; } set f(v: string) { console.log(v); } } console.log(new Set2()); // refused
class Set3 { get f(): number { return 1; } set f(v: number) { console.log(v); } } new Set3().f = "x"; // refused
class Set4 { get f(): number { return 1; } } class Got4 { get f(): number { return 1; } set f(v: number) { console.log(v); } } const b_s4: Got4 = new Set4(); console.log(b_s4); // refused
class Set5 { get f(): number { return 1; } set f(v: number) { console.log(v); } } const o_s5 = { ...new Set5() }; console.log(o_s5); // refused
class Set6 { get f(): number { return 1; } set f(v: number) { console.log(v); } } const o_s6: { f: number | string } = new Set6(); console.log(o_s6); // refused
const p_s7: [number, string?] = [1, 2]; console.log(p_s7); // refused
const p_s8: [number, string?] = [1]; const s_s8: string = p_s8[1]; console.log(s_s8); // refused
const p_s9: [number, string?] = [1]; const [, s_s9] = p_s9; const u_s9: string = s_s9; console.log(u_s9); // refused
const p_s10: [number, string?] = [1]; console.log(p_s10[2]); // refused
const p_s11: [number, string] = [1, "x"]; const q_s11: [number] = p_s11; console.log(q_s11); // refused
function f_l1(): number { type T = string; const x: T = 1; return 2; } // refused
function f_l2(): number { class A { x = 1; } return new A().x; } const a_l2: A = f_l2(); // refused
type TopT = number; function f_l3(): string { type T = string; const s: T = "x"; return s; } const n_l3: TopT = f_l3(); // refused
function f_l4(): number { type T = number; { type T = string; const y: T = 1; } const x: T = 2; return x; } // refused
function f_l5(): unknown { class A { private x = 1; } return new A().x; } // refused
function f_l6(): unknown { class A { x = 1; } class B extends A { x = "s"; } return new B(); } // refused
function f_l7(): unknown { class A { m(): number { return "x"; } } return new A(); } // refused
function f_l8(): number { class A { x: number; } return new A().x; } // refused
async function g_l9(id: number): Promise<number>; async function g_l9(id: string): Promise<string>; async function g_l9(id: number | string): Promise<number | string> { return "x"; } // refused
function o_l10<T>(x: T): T; function o_l10<T>(x: T, y: T): T[]; function o_l10<T>(x: T, y?: T): T | T[] { return [x]; } // refused
class Leaky<Inside> { v?: Inside; }
const leaked = (x: Inside): number => 1; // refused
namespace Space1 { export const a: number = "x"; } console.log(Space1.a); // refused
namespace Space2 { const a: number = 1; export const b: number = 2; } console.log(Space2.a); // refused
namespace Space3 { export const a: number = 1; } const s_n3: string = Space3.a; console.log(s_n3); // refused
namespace Space4 { type T = number; export const b: number = 2; } const s_n4: Space4.T = 1; console.log(s_n4); // refused
namespace Space5 { export type T = number; export const b: number = 2; } const s_n5: Space5.T = "x"; console.log(s_n5); // refused
namespace Space6 { export function f(): number { return b; } export const a: number = f(); const b: number = 2; } console.log(Space6.a); // refused
namespace Space9 { export const a: number = 1; } Space9.a = 2; // refused
namespace Space10 { export class C { private x: number = 1; } } console.log(new Space10.C().x); // refused
namespace Space11 { export namespace M { export function f(): number { return "x"; } } } console.log(Space11.M.f()); // refused
namespace Space14 { console.log("runs"); export const a: number = 1; } console.log(Space14.a); // refused
namespace Space15 { export class C { x: number = 1; } } class Far { y: number = 1; } const c_n15: Space15.C = new Far(); console.log(c_n15); // refused
namespace Space18 { export const a: number = Space18.b; export const b: number = 2; } console.log(Space18.a); // refused
namespace Space19 { export const o: { b: number } = Space19; export const b: number = 2; } console.log(Space19.o); // refused
console.log(Hue20.A); enum Hue20 { A } // refused
const e_n21: { readonly A: Hue21 } = Hue21; console.log(e_n21); enum Hue21 { A } // refused
class Err1 extends Error { message: number = 1; } // refused
class Err2 extends Error { readonly id: string; constructor() { super("x"); } } // refused
class Err3 extends Error { constructor() { super(1); } } // refused
class Err4 extends Error { constructor() { this.name = "x"; super("a"); } } // refused
class Err5 extends Error { code = 1; } const err5: Err5 = new Error("x"); // refused
const stack6: string = new Error("x").stack; // refused
class Err7 extends Map<string, number> {}
{ const a: `/p/${number}` = "/p/x"; console.log(a); } // refused
{ const a: `/p/${number}` = "/p/"; console.log(a); } // refused
{ const a: `/p/${number}` = "/p/01"; console.log(a); } // refused
{ const s: string = "q"; const a: `/p/${string}` = s; console.log(a); } // refused
{ const s: string = "q"; const a: `/p/${number}` = `/p/${s}`; console.log(a); } // refused
{ const s: string = "q"; const a: `/p/${string}` = `/q/${s}`; console.log(a); } // refused
{ type S = `${"a" | "b"}-${"c" | "d"}`; const x: S = "a-b"; console.log(x); } // refused
{ const f = (x: "a" | "b"): "a-1" | "b-2" => `${x}-1`; console.log(f("b")); } // refused
{ const a: `x${string}` = "xy"; const b: "xy" = a; console.log(b); } // refused
{ const r: [string, ...number[]] = ["a", "b"]; console.log(r); } // refused
{ const r: [string, ...number[]] = []; console.log(r); } // refused
{ const r: [string, ...number[]] = ["a", 1]; const n: number = r[1]; console.log(n); } // refused
{ const r: [string, ...number[]] = ["a", 1]; const [, n] = r; const m: number = n; console.log(m); } // refused
{ const r: [string, number] = ["a", 1]; const q: [string, ...number[]] = r; console.log(q); } // refused
{ const r: [string, ...number[]] = ["a"]; const q: readonly [string, number] = r; console.log(q); } // refused
{ const r: [string, ...number[]] = ["a"]; const q: (string | number)[] = r; q[0] = 1; console.log(q); } // refused
{ const r: readonly [string, ...number[]] = ["a", 1]; for (const x of r) { const n: number = x; console.log(n); } } // refused
{ const f = (...a: [string, number]): string => a[0]; console.log(f(1, "x")); } // refused
{ function f(...a: [string, number]): string { return a[0]; } console.log(f(1, "x")); } // refused
{ const g = <A extends unknown[]>(...a: A): A => a; const r: [string, number] = g<[string, number]>(1, "x"); console.log(r); } // refused
{ type F = (...a: [string, number]) => string; const f: F = (x: string, y: number) => x + y; console.log(f(1, "a")); } // refused
{ type F = (...a: [string, ...number[]]) => string; const f: F = (x: number) => "a"; console.log(f); } // refused
{ type F<A extends unknown[]> = (...a: A) => string; const f: F<[string, number]> = (x: string, y: number) => x + y; console.log(f(1, "a")); } // refused
{ const g = (...xs: [string]): string[] => [...xs]; const all: string[][] = ["a"].map(g); console.log(all); } // refused
{ const g = (...xs: [string]): string => { let last25 = ""; for (const x of xs) last25 = x; return last25; }; const h: (a: string, b: number) => string = g; console.log(h("a", 1)); } // refused
{ type G<T> = { [K in keyof T as `get_${K & string}`]: () => T[K] }; const g: G<{ a: number }> = { get_a: () => "x" }; console.log(g); } // refused
{ type G<T> = { [K in keyof T as `get_${K & string}`]: () => T[K] }; const g: G<{ a: number }> = { a: () => 1 }; console.log(g); } // refused
{ type G<T> = { [K in keyof T as Exclude<K, "a">]: T[K] }; const g: G<{ a: number; b: string }> = { b: "x" }; const n: number = g.a; console.log(n); } // refused
{ type G<T> = { [K in keyof T as "same"]: T[K] }; const g: G<{ a: number; b: string }> = { same: "x" }; const n: number = g.same; console.log(n); } // refused
{ type F<T> = T extends readonly [infer H extends string, ...unknown[]] ? H : never; const f: F<[1, "a"]> = "a"; console.log(f); } // refused
{ type F<T> = T extends readonly [infer H extends string, ...unknown[]] ? H : number; const f: F<[1, "a"]> = "a"; console.log(f); } // refused
{ type I<T> = T extends `/p/${infer R}` ? R : never; const i: I<"/p/7"> = "8"; console.log(i); } // refused
{ type I<T> = T extends `${infer A}-${infer B}` ? [A, B] : never; const i: I<"a-b-c"> = ["a-b", "c"]; console.log(i); } // refused
{ type I<T> = T extends `/p/${infer R}` ? R : never; const i: I<"/q/7"> = "7"; console.log(i); } // refused
{ type I<T> = T extends `/p/${infer R extends number}` ? R : never; const i: I<"/p/7"> = 8; console.log(i); } // refused
{ function must(x: unknown): asserts x { if (x) throw new Error("no"); } console.log(must(1)); } // refused
{ function must(x: unknown): asserts x { if (!x) return; } const f = (s: string | null): number => { must(s); return s.length; }; console.log(f(null)); } // refused
{ function must(x: unknown): asserts x { if (Math.random() > 2) return; if (!x) throw new Error("no"); } const f = (s: string | null): number => { must(s); return s.length; }; console.log(f(null)); } // refused
{ function must(x: unknown): asserts x { if (!x) throw new Error("no"); x = 0; } const f = (s: string | null): number => { must(s); return s.length; }; console.log(f("a")); } // refused
{ function must(x: unknown, y: unknown): asserts x { if (!y) throw new Error("no"); } const f = (s: string | null): number => { must(s, 1); return s.length; }; console.log(f(null)); } // refused
{ function must(x: unknown): asserts x { } const f = (s: string | null): number => { must(s); return s.length; }; console.log(f(null)); } // refused
{ function must(x: unknown): asserts x { if (!x) console.log("no"); } const f = (s: string | null): number => { must(s); return s.length; }; console.log(f(null)); } // refused
{ function must(x: unknown): asserts x { if (!x) throw new Error("no"); } const f = (s: string | number): number => { must(typeof s === "string"); const n: number = s; return n; }; console.log(f("a")); } // refused
{ type M<T> = new (n: number) => T; class A { constructor(readonly s: string) {} } const m: M<A> = A; console.log(new m(1).s.length); } // refused
{ type M<T> = new (n: number) => T; class A { constructor(readonly s: number) {} } class B { x: string = ""; } const m: M<B> = A; console.log(new m(1).x.length); } // refused
{ type M = new () => object; const f = (): object => ({}); const m: M = f; console.log(new m()); } // refused
{ class A { constructor(readonly s: number) {} } const i: InstanceType<typeof A> = { q: 1 }; console.log(i); } // refused
{ const f = (a: string, b: number): string => a + b; const p: Parameters<typeof f> = [1, "q"]; console.log(p); } // refused
{ const f = (a: string, b: number): string => a + b; const p: [string] = ["a"]; console.log(f(...p)); } // refused
{ const f = (a: string, b: number): string => a + b; const p: [string, number, number] = ["a", 1, 2]; console.log(f(...p)); } // refused
{ const f = (a: string, b: number): string => a + b; const p: [number, string] = [1, "a"]; console.log(f(...p)); } // refused
{ const f = (a: string, b: number): string => a + b; const p: [string, ...number[]] = ["a"]; console.log(f(...p)); } // refused
{ const f = (a: string, ...b: number[]): string => a + b.length; const p: [string, string] = ["a", "b"]; console.log(f(...p)); } // refused
{ const f = (a: string): string => a; const p: string[] = []; console.log(f(...p)); } // refused
{ const f = (...a: [string, number?]): number => a[1]; console.log(f("x")); } // refused
{ const f = (...a: [string, number?]): string => a[0]; console.log(f("x", "y")); } // refused
{ const f = (...a: [string, number?]): string => a[0]; const g: (a: string, b: string) => string = f; console.log(g("x", "y")); } // refused
{ const f = (...a: [string] | [number, number]): number => a.length; console.log(f("x", 1)); } // refused
{ const o = { a: 1, b: true } satisfies Record<string, string | number>; console.log(o); } // refused
{ const o = { a: 1, b: "x" } satisfies Record<string, string | number>; const n: number = o.b; console.log(n); } // refused
{ type U = Capitalize<"ab" | "cd">; const u: U = "ab"; console.log(u); } // refused
{ type U = Uppercase<"ab">; const u: U = "Ab"; console.log(u); } // refused
{ type R = ReturnType<() => string>; const r: R = 1; console.log(r); } // refused
{ type J = string & number; const j: J = "a"; console.log(j); } // refused
{ type J = ("a" | "b") & ("b" | "c"); const j: J = "a"; console.log(j); } // refused
{ type J = string & { readonly brand: "x" }; const j: J = "a"; console.log(j); } // refused
{ type A2 = Awaited<Promise<string>>; const a: A2 = 1; console.log(a); } // refused
{ type E = Extract<string | number, string>; const e: E = 1; console.log(e); } // refused
{ function f<T extends string>(x: T): `a${T}` { return `a${x}`; } const r: "ab" = f("c"); console.log(r); } // refused
{ type P<T> = T extends [infer A, infer B] ? A : string; const p: P<[1, 2, 3]> = 1; console.log(p); } // refused
{ class C { static { console.log(C.m + 1); } static m: number = 1; } } // refused
{ class C { static n: number = 1; static { C.n = "x"; } } } // refused
{ let x: string | null = "a"; if (x !== null) { class C { static { x = null; } } console.log(x.length); } } // refused
{ let x: string | null = "a"; class C { static { x = null; } } const f = (): number => x.length; console.log(f()); } // refused
{ class C { static { console.log(this.q); } } } // refused
{ class C { static { return; } } } // refused
{ async function* g(): AsyncGenerator<number> { yield "a"; } console.log(g); } // refused
{ async function* g(): AsyncGenerator<number> { yield Promise.resolve("a"); } console.log(g); } // refused
{ async function* g(): AsyncGenerator<number> { yield 1; } const f = async (): Promise<void> => { for await (const s of g()) { const t: string = s; console.log(t); } }; f(); } // refused
{ async function* g(): AsyncGenerator<number> { yield 1; } const f = (): void => { for (const s of g()) console.log(s); }; f(); } // refused
{ async function* g(): Generator<number> { yield 1; } console.log(g); } // refused
{ function* g(): AsyncGenerator<number> { yield 1; } console.log(g); } // refused
{ async function* g(): AsyncGenerator<number> { yield* ["a"]; } console.log(g); } // refused
{ async function* h(): AsyncGenerator<string> { yield "a"; } async function* g(): AsyncGenerator<number> { yield* h(); } console.log(g); } // refused
{ async function* g(): AsyncGenerator<number> { yield 1; } g().next().then((r) => { const n: number = r.value; console.log(n); }); } // refused
{ interface Box<T = string> { v: T } const b: Box = { v: 1 }; console.log(b); } // refused
{ interface Box<T, U = T> { v: T; u: U } const b: Box<string> = { v: "a", u: 1 }; console.log(b); } // refused
{ interface Box<T, U = T> { v: T; u: U } const b: Box = { v: "a", u: "b" }; console.log(b); } // refused
{ async function* g(): AsyncGenerator<number> { const s: string = yield 1; console.log(s.length); } console.log(g); } // refused
{ async function* g(): AsyncGenerator<number, string> { return 1; } console.log(g); } // refused
{ async function* g(): AsyncGenerator<Promise<number>> { yield Promise.resolve(1); } g().next().then((r) => { if (r.value !== undefined) r.value.then((n) => console.log(n)); }); } // refused
function widerRest<A extends unknown[], B extends unknown[]>(f: (...a: A) => void): (...b: B) => void { return f; } // refused
function looseRest<A extends unknown[]>(f: (...a: A) => void): void { f(1, 2); } // refused
function anyRest<A extends unknown[]>(f: (...a: A) => void): void { const x: unknown[] = []; f(...x); } // refused
function longRest<A extends unknown[]>(f: (n: number, ...a: A) => void, xs: A): void { f(1, ...xs, 1); } // refused
function noRest<A extends unknown[]>(f: (n: number, ...a: A) => void): void { f(1); } // refused
function pushedRest<A extends unknown[]>(...a: A): A { a.push("x"); return a; } // refused
function plusOf(n: number, m: number): number { return n + m; }
function kOf(this: { k: number }): number { return this.k; }
{ plusOf.apply(null, [1]); } // refused
{ plusOf.apply(null, [1, "2"]); } // refused
{ plusOf.call(null, 1, "2"); } // refused
{ plusOf.bind(null)(3); } // refused
{ kOf(); } // refused
{ kOf.call({ z: 1 }); } // refused
{ const free: () => number = kOf; console.log(free); } // refused
{ const o = { k: "s", kOf }; o.kOf(); } // refused
{ const o: { k: string; f: (this: { k: string }) => string } = { k: "s", f() { return this.k * 2; } }; console.log(o); } // refused
function toText(f: (this: never, n: number) => number, c: ClassMethodDecoratorContext): (n: string) => number { return (n: string): number => 1; }
function ofText(f: (this: never, n: string) => number, c: ClassMethodDecoratorContext): undefined {}
const givesVoid = (f: unknown, c: ClassMethodDecoratorContext): void => {};
class Dec1 { @toText m(n: number): number { return n; } } // refused
class Dec2 { @ofText m(n: number): number { return n; } } // refused
class Dec3 { @givesVoid m(n: number): number { return n; } } // refused
class Dec4 { @((v, c) => () => "s") f: number = 1; } // refused
class Dec5 { @((v: undefined, c: ClassMethodDecoratorContext) => {}) f: number = 1; } // refused
class Dec6 { @((v, c) => {}) accessor q: number; constructor() { this.q = 1; } } // refused
class Dec7 { k: number = 1; @((v, c) => { c.addInitializer(function (this: Dec7) { console.log(this.k); }); }) m(): void {} } // refused
class Dec8 { @((v, c) => { const n: number = c.access.get({}); console.log(n); }) f: number = 1; } // refused
class Dec9 { k: number = 1; @((v, c) => function (this: Dec8): number { return this.f; }) m(): number { return this.k; } } // refused
class Dec10 { @((t, c) => ({ get: () => "s" })) accessor q: number = 1; } // refused
class Dec11 { @((f, c) => () => "s") get g(): number { return 1; } } // refused
@((C) => C) class Dec12 { static n: number = 1; } // refused
@((C) => 5) class Dec13 { n: number = 1; } // refused
@((C) => Dec13) class Dec14 { s: string = "s"; } // refused
@((C) => { new C("x"); }) class Dec15 { n: number; constructor(n: number) { this.n = n; } } // refused
type W1 = { v: string | number };
function open1(x: W1): number { const w = (): undefined => { x.v = 3; return undefined; }; if (typeof x.v === "string") { w(); return x.v.length; } return 0; } // refused
function open2(a: string | number): number { const w = (): undefined => { a = 3; return undefined; }; if (typeof a === "string") { w(); return a.length; } return 0; } // refused
type AB1 = { k: "a", x: number } | { k: "b", y: string };
function open3(s: AB1): number { if (s.k === "a") { s.k = "b"; return s.x; } return 0; } // refused
const open4: string[] = [passed2((a: number): string => "none")]; // refused
function passed2<Args extends unknown[], R>(f: (...args: Args) => R, ...args: Args): R { return f(...args); }
class Boxed1<T> { readonly v: T; constructor(v: T) { this.v = v; } }
class NumBoxed1 extends Boxed1<number> { }
new NumBoxed1("a"); // refused
class Bare1 extends Boxed1 { } // refused
class Late1 { static n: number; static { console.log(Late1.n); Late1.n = 3; } } // refused
class Late2 { static n: number; static { Late2.n = "a"; } } // refused
class Line1 { [Symbol.iterator](): number[] { return [1]; } }
for (const x of new Line1()) console.log(x); // refused
class Line2 { *[Symbol.iterator](): Generator<string, void, unknown> { yield "a"; } }
const line2: number[] = [...new Line2()]; // refused
const line3 = { "[Symbol.iterator]": (): number => 1 }; // refused
class Line4 { *["[Symbol.iterator]"](): Generator<string, void, unknown> { yield "a"; } } // refused
abstract class Kinded1 { abstract readonly kind: string; plain(): this is Kinded2 { return this.kind === "x"; } } // refused
class Kinded2 extends Kinded1 { readonly kind: string = "a"; readonly r: number = 1; }
class Kinded3 extends Kinded1 { other(): number { return 1; } }
new Kinded3(); // refused
class Kinded4 extends Kinded1 { readonly kind: number = 1; } // refused
abstract class Kinded5 { abstract kind: string; n: number; constructor() { this.n = this.kind.length; } } // refused
function wrong1(x: number): y is string { return true; } // refused
class Wide1 { k: string | number = 1; m(): string | number { return 1; } }
class Narrow1 extends Wide1 { k: string = "b"; } // refused
class Narrow2 extends Wide1 { m(): string | number | boolean { return true; } } // refused
type Never1 = { a: number } & { a: string }; // refused
class Counts1 extends Map<string, number> { readonly log: string[] = []; set(k: string, v: number): Map<string, number> { this.log.push(k); return this; } } // refused
class Counts2 extends Map<string, number> { ok(): number { return this.get(1) ?? 0; } } // refused
class Counts3 extends Map<string, number> { ok(): number { return 1; } }
const counts3: Map<string, string> = new Counts3(); // refused
const counts4 = new Counts3([[1, 2]]); // refused
const counts5: Counts3 = new Map<string, number>(); // refused
class Counts6 extends Map { } // refused
const forged1 = { "#held@lib#library": new Map<string, number>() }; // refused
abstract class Got1 { abstract get k(): string; }
class Given1 extends Got1 { a(): number { return 1; } }
new Given1(); // refused
type PathA = { b: { c: string } | undefined; k: string | number; xs: number[]; f: () => void };
const pathWipe = (x: PathA): undefined => { x.b = undefined; return undefined; };
export const path1 = (a: PathA): string => { if (a.b) { pathWipe(a); return a.b.c; } return ""; }; // refused
export const path2 = (a: PathA): string => { if (!a.b) return ""; l: { if (a.k === 1) { a.b = undefined; break l; } } return a.b.c; }; // refused
export const path3 = (a: PathA): string => { if (!a.b) return ""; const g = (): string => a.b.c; a.b = undefined; return g(); }; // refused
export const path4 = (a: PathA, b: PathA): string => { if (!a.b) return ""; b.b = undefined; return a.b.c; }; // refused
export const path5 = (a: PathA): string => { if (!a.b) return ""; for (let i = 0; i < 2; i += a.b.c.length) { a.b = undefined; } return ""; }; // refused
export const path6 = async (a: PathA): Promise<string> => { if (!a.b) return ""; await Promise.resolve(1); return a.b.c; }; // refused
export const path7 = (a: PathA): 0 | 1 => { if (a.xs.length === 0) { a.xs.push(1); const n: 0 = a.xs.length; return n; } return 1; }; // refused
export const path8 = (a: PathA): string => { if (!a.b) return ""; try { if (a.k === 1) { a.b = undefined; throw new Error("x"); } } catch (e) { return a.b.c; } return ""; }; // refused
export const path9 = (a: PathA): string => { if (!a.b) return ""; switch (a.k) { case 1: { if (a.xs.length > 0) { a.b = undefined; break; } break; } default: { return ""; } } return a.b.c; }; // refused
export const path10 = (a: PathA | undefined): string => { if (a?.b?.c === "x") return "x"; return a.k === 1 ? "a" : "b"; }; // refused
class PathG { get b(): string | undefined { return Math.random() > 0.5 ? "a" : undefined; } }
export const path11 = (g: PathG): number => { if (g.b) return g.b.length; return 0; }; // refused
export const path12 = (a: PathA): string => { const u = (pathWipe(a) ?? a.b); if (a.b && [pathWipe(a), a.b.c].length > 0) return "q"; return ""; }; // refused
export const path13 = (a: PathA): string => { if (a.b) { const { b = (pathWipe(a), 1) } = { b: 1 }; return a.b.c; } return ""; }; // refused
export const path14 = (a: PathA): string => { while (a.b) { a.f(); return a.b.c; } return ""; }; // refused
export const path15 = (a: PathA): string => { if (a.b && (a.b = undefined, true)) return a.b.c; return ""; }; // refused
export const path16 = (a: PathA, c: PathA): string => { if (a.b) { const a = c; return a.b.c; } return ""; }; // refused
export const path17 = (a: PathA): string => { if (a.b) { [1].forEach(() => { a.b = undefined; }); return a.b.c; } return ""; }; // refused
export const path18 = (o: { "b.c": string; b: { c: string | undefined } }): string => { if (o["b.c"]) return o.b.c; return ""; }; // refused
type KeyU = { a: number; b: string; readonly c: number; m(): number };
export const keyB1 = <K extends keyof KeyU>(u: KeyU, k: K): number => u[k]; // refused
export const keyB2 = <K extends "a" | "b">(u: KeyU, k: K, v: KeyU[K]): undefined => { u[k] = v; return undefined; };
export const keyB3 = (u: KeyU, k: "a" | "b"): undefined => { keyB2(u, k, "x"); return undefined; }; // refused
export const keyB4 = <K extends "a" | "c">(u: KeyU, k: K, v: KeyU[K]): undefined => { u[k] = v; return undefined; }; // refused
export const keyB5 = <T, K extends keyof T>(t: T, k: K, v: T[K]): undefined => { t[k] = v; return undefined; }; // refused
export const keyB6 = <K extends "a" | "b">(u: KeyU, k: K, j: K): undefined => { u[k] = u[j]; return undefined; }; // refused
const keyGet = <T, K extends keyof T>(t: T, k: K): T[K] => t[k];
export const keyB7 = (u: KeyU): number => keyGet(u, "m")(); // refused
export const keyB8 = (u: KeyU): number => keyGet(u, "zz"); // refused
export const keyB9 = (u: KeyU): number => keyGet(u, "b"); // refused
export const keyB10 = <T>(t: T, k: string): unknown => t[k]; // refused
export const keyB11 = <T, S>(t: T, k: keyof S): unknown => t[k]; // refused
export const keyB12 = <T>(t: T): keyof T => "a"; // refused
export const keyB13 = <T, K extends keyof T>(t: T, k: K): number => t[k]; // refused
export const keyB14 = <T, K extends keyof T>(t: T, k: K, j: keyof T): T[K] => t[j]; // refused
export const keyB15 = <M, K extends keyof M>(hs: { [P in keyof M]?: ((e: M[P]) => void)[] }, k: K, e: M[K]): undefined => { hs[k] = [(x: string) => {}]; return undefined; }; // refused
export const keyB16 = <M, K extends keyof M>(hs: { [P in keyof M]?: ((e: M[P]) => void)[] }, ks: K[], e: M[K]): undefined => { for (const k of ks) hs[k]?.forEach((h) => h(e)); return undefined; }; // refused
export const keyB17 = <M, K extends keyof M>(hs: { -readonly [P in keyof M]: M[P] }, k: K): M[K] => hs[k]; // refused
class KeyC { #p: number = 1; q: number = 2; } 
export const keyB18: keyof KeyC = "p"; // refused
export const keyB19 = <T, K extends keyof T>(t: T, k: K): boolean => { if (t[k]) return true; return keyGet(t, k) !== undefined; };
type Let_S = string | undefined;
const Let_call = (f: () => void): undefined => { f(); return undefined; };
export const Let_n1 = (s: Let_S): number => { let x: Let_S = s; if (!x) return 0; Let_call(() => { x = undefined; }); return x.length; }; // refused
export const Let_n2 = (s: Let_S): number => { let x: Let_S = s; if (!x) return 0; x = undefined; return x.length; }; // refused
export const Let_n3 = (s: Let_S): number => { let x: Let_S = s; if (!x) return 0; for (let i = 0; i < 2; i += 1) { Let_call(() => { console.log(x.length); }); x = undefined; } return 0; }; // refused
export const Let_n4 = (s: Let_S): number => { let x: Let_S = s; if (!x) return 0; for (let i = 0; i < 2; i += 1) { const l: number = x.length; x = undefined; } return 0; }; // refused
export const Let_n5 = (s: Let_S, b: boolean): number => { let x: Let_S = s; if (!x) return 0; l: { if (b) { x = undefined; break l; } } return x.length; }; // refused
export const Let_n6 = (s: Let_S, b: boolean): number => { let x: Let_S = s; if (!x) return 0; try { if (b) { x = undefined; throw new Error("q"); } } catch (e) { return x.length; } return 0; }; // refused
export const Let_n7 = (s: Let_S, b: number): number => { let x: Let_S = s; if (!x) return 0; switch (b) { case 1: { x = undefined; break; } default: { b += 1; } } return x.length; }; // refused
export const Let_n8 = (s: Let_S, b: boolean): number => { let x: Let_S = s; if (b) { x = "a"; } return x.length; }; // refused
export const Let_n9 = (s: Let_S): number => { let x: Let_S = s; if (!x) return 0; { let x: Let_S = undefined; Let_call(() => { x = "a"; }); } { let x: Let_S = "a"; if (x) { x = undefined; } return x.length; } }; // refused
let Let_top1: Let_S = "a";
export const Let_n10 = async (): Promise<number> => { if (!Let_top1) return 0; await Promise.resolve(1); return Let_top1.length; }; // refused
Let_top1 = undefined;
export const Let_n11 = (s: Let_S): number => { let x: Let_S = s; const f = (): undefined => { x = undefined; return undefined; }; if (!x) return 0; f(); return x.length; }; // refused
export const Let_n12 = (s: Let_S): number => { let x: Let_S = s; while (x === undefined) { if (Math.random() > 2) break; x = "a"; } return x.length; }; // refused
export const Let_n13 = (s: Let_S): number => { let x: Let_S = "a"; const f = (): number => x.length; x = s; return f(); }; // refused
export const Let_n14 = (s: Let_S, r: Let_S): number => { let x: Let_S = s; if (x && (x = r, true)) return x.length; return 0; }; // refused
export const Let_n15 = (s: string | number): string => { let x: string | number = 1; x = s; return x.trim(); }; // refused
class Let_Cx { p: Let_S = "a"; q(): undefined { this.p = undefined; return undefined; } r(): number { this.p = "b"; this.q(); return this.p.length; } } // refused
export const Let_n16 = (s: Let_S): number => { let x: Let_S = s; if (!x) return 0; const y = [(x = undefined), x.length]; return y.length; }; // refused
export const Let_n17 = (s: Let_S): number => { let x: Let_S = s; if (!x) return 0; do { console.log(x.length); x = undefined; } while (Math.random() > 0.5); return 0; }; // refused
export const Let_n18 = (s: Let_S): number => { let x: Let_S = s; if (!x) return 0; const g = function* (): Generator<number> { yield 1; x = undefined; }; for (const k of g()) { console.log(k); } return x.length; }; // refused
export const Let_n19 = (b: boolean): number => { let m: string; if (b) { m = "a"; } return m.length; }; // refused
export const Let_n20 = (): number => { let m: string; const f = (): number => m.length; const r = f(); m = "a"; return r; }; // refused
export const Let_n21 = (): number => { let m: string; const r = g2(); m = "a"; return r; function g2(): number { return m.length; } }; // refused
let Let_top2: string;
export const Let_n22 = (): number => Let_top2.length; // refused
export const Let_23 = (): number => { for (let i: string; Math.random() > 0.5; ) { return i.length; } return 0; }; // refused
function Let_24(): number { return Let_25().length; } // refused
let Let_26: string;
const Let_25 = () => Let_26;
export const js_2 = { a: 1, get b() { return this.a; }, a: "x" }; // refused
export const js_3: { readonly b: number } = { get b() { return Math.random(); } }; // refused
export const js_4 = { get b() { return this.c; }, c: 1 }; // refused
export const js_5 = (n: number): number => js_5("a"); // refused
export const js_6: number = js_6 + 1; // refused
export const js_7 = (x: number[] | undefined): string[] => x ?? []; // refused
function js_def<T>(x: T | undefined): x is T { return x !== undefined; }
export const js_8: string[] = [1, undefined].filter(js_def); // refused
export const js_9 = (x: number | undefined | null): undefined | null => { if (js_def(x)) return null; return x; }; // refused
type Rd_Shape = { kind: "circle"; r: number } | { kind: "sq"; s: number };
type Rd_Hold = { sh: Rd_Shape };
export const Rd_a1 = (s: Rd_Shape, o: Rd_Shape): number => { const { kind } = s; if (kind === "circle") return o.r; return 0; }; // refused
export const Rd_a2 = (s: { k: string | number }): string => { const k = s.k; s.k = 1; if (k === "a") return s.k; return ""; }; // refused
export const Rd_a3 = (s: { k: "a" | "b" }, f: () => void): "a" => { const k = s.k; f(); if (k === "a") return s.k; return "a"; }; // refused
export const Rd_b1 = <T extends object>(p: T & { id: string }): number => p.id; // refused
export const Rd_b2 = <T extends object>(p: T): T & { id: string } => p; // refused
export const Rd_b3 = <T extends object>(p: { id: string }): T & { id: string } => p; // refused
export const Rd_b4 = <T extends object>(p: T): T & { id: string } => ({ ...p, id: "a" }); // refused
export const Rd_c1 = { set x(v: number) { console.log(v); } }; // refused
export const Rd_c2 = { get x(): number { return 1; }, set x(v: string) { console.log(v); } }; // refused
namespace Rd_N1 { const hid = 1; export const pi = hid; }
namespace Rd_N1 { export const q = hid; } // refused
namespace Rd_N2 { export const pi = 1; }
namespace Rd_N2 { export const q = pi; } // refused
namespace Rd_N3 { export const pi = 1; } // refused
console.log(Rd_N3.late === 1);
namespace Rd_N3 { export const late = 1; } // refused
namespace Rd_N4 { export const pi = 1; } // refused
namespace Rd_N4 { export const pi = "a"; } // refused
type Re_NB<T> = T extends `${infer B extends "a" | "b"}-${infer N extends number}` ? [B, N] : "no";
export const Re_nb: Re_NB<"b-12"> = ["b", 13]; // refused
export const Re_nc: Re_NB<"c-12"> = ["b", 12]; // refused
function Re_o1(a: string, ...b: string[]): string; function Re_o1(a: number, ...b: number[]): number; function Re_o1(a: string | number, ...b: (string | number)[]): string | number { return b.length > 0 ? "x" : a; } // refused
export const Re_o2 = (): number => Re_o1("a", "b"); // refused
function Re_o3(a: string, ...b: string[]): string; function Re_o3(a: string | number, b?: number): string { return String(b); }
export const Re_o4 = Re_o3("a", "b");
function Re_p1(a: unknown, k: "s"): a is string; function Re_p1(a: unknown, k: "n"): a is number; function Re_p1(a: unknown, k: "s" | "n"): boolean { return k === "s" ? typeof a === "string" : typeof a === "string"; } // refused
export const Re_p2 = (v: unknown): string => Re_p1(v, "n") ? v : ""; // refused
function Re_g1(a: string): Generator<string>; function Re_g1(a: number): Generator<number>; function* Re_g1(a: string | number): Generator<string | number> { yield "a"; console.log(a); } // refused
export const Re_g2 = (): Generator<string> => Re_g1(1); // refused
const Re_bag: { k: string | number } = { k: "a" };
const Re_loud = (x: unknown): x is string => { Re_bag.k = 1; return typeof x === "string"; };
export const Re_l1 = (): string => { if (Re_loud(Re_bag.k)) return Re_bag.k; return ""; }; // refused
const Re_quiet = (x: unknown): x is string => typeof x === "string";
export const Re_l2 = (f: (x: unknown) => x is string): string => { if (f(Re_bag.k)) return Re_bag.k; return ""; }; // refused
export const Re_l3 = (): string => { if (!Re_quiet(Re_bag.k)) return Re_bag.k; return ""; }; // refused
export const Re_s1: (x: unknown) => x is string = Re_loud;
type Re_T1 = readonly [string, number]; export const Re_t1: Re_T1[1] = "a"; export const Re_t2: Re_T1[2] = 1; // refused
export const Re_d1 = ({ b: { c } = {} }: { b?: { c: string } }): string => c; // refused
export const Re_d2 = ({ xs = [] }: { xs?: string[] }): number[] => xs; // refused
export class Re_Q { #a = 1; has(o: string): boolean { return #a in o; } } // refused
export class Re_W { static readonly z = new Re_W(); static n: string = "a"; m(): number { return Re_W.z; } } // refused
export const Re_h = (a: string, b = a): number => b; // refused
export class Re_W2 { static readonly z: Re_W2 = new Re_W2(); static readonly k: number = 1; j = Re_W2.k; } // refused
let Re_vv: unknown = "a"; const Re_two = (a: unknown, _b: unknown): a is string => typeof a === "string"; if (Re_two(Re_vv, Re_vv = 1)) { const zz: string = Re_vv; console.log(zz); } // refused
if (Re_p1(Re_vv, "n")) { const zz: string = Re_vv; console.log(zz); } // refused
type Rf_T = string; export const Rf_f = <T,>(x: T): { a: T } => { type L = { a: T }; const l: L = { a: x }; return l; }; // refused
export const Rf_g = () => { type L = { a: number }; const l: L = { a: 1 }; return l; }; export const Rf_gs: string = Rf_g().a; // refused
const Rf_o1 = { a: 1, b: "x" }; Object.assign(Rf_o1, { a: "s" }); // refused
Object.assign(Rf_o1, { z: 1 }); // refused
const Rf_o2: { b: string } = Rf_o1; Object.assign(Rf_o1, Rf_o2); // refused
const Rf_ro: { readonly a: number } = { a: 1 }; Object.assign(Rf_ro, { a: 2 }); // refused
export const Rf_n: string | undefined = [1][Symbol.iterator]().next().value; // refused
export const Rf_d = [1][Symbol.iterator]; // refused
export const Rf_h = () => { class K { #p = 1; q = "a"; m(): number { return this.#p; } } return new K(); }; export const Rf_hq: number = Rf_h().q; export const Rf_hm: number = Rf_h().m(); // refused
export const Rf_u: Rf_T = "a";
export const Rf_w = Object.assign({ a: 1 }, { a: "x" }).a + 1; export const Rf_w2: number = Object.assign({ a: 1 }, { a: "x" }).a; // refused
abstract class Rg_Ab { constructor(readonly tag: string) {} abstract id(): string; } class Rg_Im { constructor(readonly tag: number) {} id(): string { return ""; } }
type Rg_AC = abstract new (t: string) => Rg_Ab; export const Rg_a1: Rg_AC = Rg_Im; // refused
export const Rg_a2 = (C: Rg_AC): Rg_Ab => new C("a"); // refused
export const Rg_a3: new (t: string) => Rg_Ab = Rg_Ab; // refused
const Rg_args = (...a: [string] | [number, string]): string => a.length === 1 ? a[0] : a[1];
Rg_args(1); // refused
Rg_args("a", "b"); // refused
export const Rg_a4 = (...a: [string] | [number, string]): string => a[0]; // refused
export const Rg_a5: (a: number) => string = Rg_args; // refused
export const Rg_a6: (...a: [string] | [number, string]) => string = (a: string): string => a; // refused
export function Rg_ev(...a: [kind: "n", v: number] | [kind: "s", v: string]): string { return a[0] === "n" ? a[1] : a[1]; } // refused
type Rg_On = (...a: ["open", number] | ["close"]) => string; export const Rg_on: Rg_On = (...a) => a[1]; // refused
export class Rg_E { emit(...a: string[]): number[] { return a; } } new Rg_E().emit("a", 1); // refused
const Rh_e = [1, 2]; Rh_e.length = 3; // refused
export const Rh_u: number = new Uint8Array(4)[0]; // refused
new Uint8Array(4)[0] = "a"; // refused
new Uint8Array(4)[0] = 1n; // refused
export const Rh_m: string[] = "a".match(/(b)?a/) ?? []; // refused
export const Rh_n: string | undefined = "a".match(/(b)?a/)?.[0]; export const Rh_o = (m: RegExpExecArray): string => m[1]; // refused
class Rh_Q { q: { where?: string } = {}; clear(): string { this.q.where = undefined; return ""; } id(a: string, b: string): string { return a + b; } go(): string { if (this.q.where) return this.id(this.clear(), this.q.where); return ""; } } console.log(new Rh_Q().go()); // refused
const Rh_l: { body: string } | undefined = [{ body: "x" }].at(-1); const Rh_b = undefined as string | undefined; if (Rh_l?.body === Rh_b) console.log(Rh_l.body); // refused
export const Rh_c = (): number => { const a = (): string => b(); const b = (): number => 1; return a().length; }; // refused
export const Rh_t: { parse(v: unknown): { ok: true; value: string } } = { parse: (v) => { return { ok: true, value: v }; } }; // refused
const Ri_n = [1, 2], Ri_b = [1n], Ri_s = ["a"], Ri_o: { v?: { n: number } } = {};
export const Ri_1: number = Ri_n[5]; // refused
export const Ri_2: string = Ri_s[5] + Ri_s[6]; // refused
export const Ri_3: bigint = Ri_b[5] + Ri_b[6]; // refused
export const Ri_4: bigint = -Ri_b[5]; // refused
export const Ri_5: { n: number } = Ri_o.v!; // refused
Ri_o.v.n; // refused
export const Ri_6: number[] = [Ri_n[5]]; // refused
Ri_n.push(Ri_n[5]); // refused
export const Ri_7 = { ...Ri_s[5] }; // refused
export const Ri_8 = (m: Map<string, number>): number => m.get("a")!; // refused
export const Ri_9 = (r: Record<string, { n: number }>): number => r["a"]?.n; // refused
export const Ri_10 = (x: { v?: { n: number } } | null): { n: number } => x!.v; // refused
export const Ri_11: string = (undefined as string | undefined) as string; // refused
{ const r = Ri_s[5]; const t: string = r; console.log(t); } // refused
{ const [r] = Ri_s; const t: string = r; console.log(t); } // refused
export const Ri_12 = (s: (string | undefined)[]): number => s[0].length; // refused
export const Rj_a = (n: number): number => { for (;;) { if (n > 1) return n; if (n < 0) break; n++; } }; // refused
export const Rj_b = (n: number): number => { out: for (;;) { for (;;) { if (n > 1) break out; n++; } } }; // refused
export const Rj_c = (n: number): number => { while (n < 3) { if (n === 2) return n; n++; } }; // refused
export const Rj_d = (s: string, re: RegExp): number | undefined => { const m = s.match(re); return m ? m.index + 1 : 0; }; // refused
interface Rk_S { e?: string[]; n?: number | string }
const Rk_wipe = (s: Rk_S): string => { s.e = undefined; s.n = "x"; return "a"; };
let Rk_gone: string | null = "a"; const Rk_drop = (): boolean => { Rk_gone = null; return false; };
type Rk_K = "a" | "b"; const Rk_pick = (): Rk_K => "a";
type Rk_T = null | number | number[];
export const Rk_a1 = (s: Rk_S, xs: string[]): number => { if (s.e && xs.includes(Rk_wipe(s))) return s.e.length; return 0; }; // refused
export const Rk_a2 = (s: Rk_S, xs: string[]): number => { if (s.e && !xs.includes(Rk_wipe(s))) return s.e.length; return 0; }; // refused
export const Rk_a3 = (s: Rk_S, xs: string[]): number => { if (s.e) { xs.push(Rk_wipe(s)); return s.e.length; } return 0; }; // refused
export const Rk_a4 = (s: Rk_S): number => { if (s.e && Array.isArray(Rk_wipe(s))) return 1; if (s.e && !Array.isArray(Rk_wipe(s))) return s.e.length; return 0; }; // refused
export const Rk_a5 = (s: Rk_S, k: string, o: { [k: string]: number }): number => { if (s.e) { delete o[Rk_wipe(s)]; return s.e.length; } return 0; }; // refused
export const Rk_b1 = (k: string): Record<string, number> => ({ [k]: 1, a: "x" }); // refused
export const Rk_b2 = (k: string, p: Record<string, number>): Record<string, number> => ({ ...p, [k]: "x" }); // refused
export const Rk_b3 = (k: string): { a: number } => ({ a: 1, [k]: "x" }); // refused
export const Rk_b4 = (k: string): { a: number } => ({ [k]: 1 }); // refused
export const Rk_c1 = (x: string | number | null): string => { if (typeof x === "string" || typeof x === "number") return x; return ""; }; // refused
export const Rk_c2 = (x: string | number | null, y: boolean): number => { if (typeof x === "number" || y) return x; return 0; }; // refused
export const Rk_c3 = (x: string | null, y: string | null): string => { if (!(x === null && y === null)) return x; return ""; }; // refused
export const Rk_c5 = (): string => { if (Rk_gone !== null) { if (Rk_drop() || true) return Rk_gone; } return ""; }; // refused
export const Rk_d1 = (f: (...a: number[]) => void): ((x: string) => void) => f; // refused
export const Rk_d2 = (go: (f: (...a: number[]) => void) => void): void => go((a: number) => { a.toFixed(); }); // refused
export const Rk_d3 = (go: (f: (...a: number[]) => void) => void): void => go((a: string | undefined) => { a?.length; }); // refused
export const Rk_e1 = (s: string): string[] => s.split(/(a)|b/); // refused
export const Rk_e2 = (s: string): string[] => s.split(/(?<x>a)|b/); // refused
export const Rk_e3 = (s: string, r: RegExp): string[] => s.split(r); // refused
export const Rk_g1 = (x: (string | number[])[]): number[] => x.flat(); // refused
export const Rk_h1 = (o: { a: number; [k: string]: number }, k: string): boolean => delete o[k]; // refused
export const Rk_h2 = (o: { readonly [k: string]: number }, k: string): boolean => delete o[k]; // refused
export const Rk_h3 = (o: { a: number }): boolean => delete o.a; // refused
export const Rk_i1 = (o: object): Record<string, unknown> => o; // refused
export const Rk_i2 = (o: object): Readonly<Record<string, number>> => o; // refused
export const Rk_j1 = (): void => { let k = Rk_pick(); k = "c"; }; // refused
export const Rk_j2 = (o: { x?: string }): { x: string } => o; // refused
const Rk_isA = (v: Rk_T): v is number[] => typeof v === "object"; // refused
const Rk_isB = (v: unknown): v is { a: string } => typeof v === "object" && v !== null; // refused
export const Rk_l1 = (m: Map<string, string[]>, k: string): number => { let p = m.get(k); if (p || m.set(k, (p = [])) || true) return p.length; return 0; }; // refused
export const Rk_m2 = +{}; // refused
declare const Rm_tag: unique symbol; type Rm_Id = string & { readonly [Rm_tag]: "Id" }; type Rm_Uid = string & { readonly [Rm_tag]: "Uid" }; type Rm_Eur = number & { readonly __brand: "eur" };
export const Rm_a = (s: string): Rm_Id => s; // refused
export const Rm_b = (u: Rm_Uid): Rm_Id => u; // refused
export const Rm_c = (n: number): Rm_Id => n as Rm_Id; // refused
export const Rm_d = (n: Rm_Eur): string => n.__brand; // refused
export const Rm_e = (x: Rm_Id | number): number => { const t = (y: string | number): y is Rm_Id => typeof y === "string" && y.length > 3; return t(x) ? 1 : x; }; // refused
export const Rm_f = (n: string | number): n is Rm_Id => true; // refused
class Rm_R { [Symbol.dispose](): void {} }
export const Rm_g = (): void => { using x = { a: 1 }; }; // refused
export const Rm_h = (): void => { using x = new Rm_R(); x = new Rm_R(); }; // refused
class Rm_T { [Symbol.toPrimitive](): string { return ""; } } // refused
const Rm_k = "kk"; interface Rm_K { [Rm_k]: number } export const Rm_i: Rm_K = { [Rm_k]: "2" }; // refused
type Rm_Deep<T> = T extends object ? { readonly [X in keyof T]: Rm_Deep<T[X]> } : T; export const Rm_j: Rm_Deep<{ a: { b: number[] } }> = { a: { b: [1] } };
Rm_j.a.b.push(1); // refused
type Rm_Cat<A extends unknown[], B extends unknown[]> = [...A, ...B]; export const Rm_l: Rm_Cat<[1, 2], [3]> = [1, 3, 2]; // refused
export const Rm_m = <T extends unknown[]>(...xs: T): T => ["a", ...xs]; // refused
export const Rm_n = <T extends unknown[]>(xs: [string, ...T]): T => { const [, ...r] = xs; return r; }; // refused
export const Rm_o = <T extends unknown[]>(xs: T): [string, ...T] => ["a", "b", ...xs]; // refused
export const Rm_p = <T extends unknown[]>(xs: T): [string, ...T] => ["a"]; // refused
export const Rm_q = <T extends unknown[], U extends unknown[]>(xs: U): [string, ...T] => ["a", ...xs]; // refused
export const Rm_r = <T extends unknown[]>(f: (...a: T) => void, xs: [string, ...T]): void => { f(xs[0]); }; // refused
export const Rm_s = <T extends unknown[]>(f: (...b: T) => void, xs: [string, ...T]): void => { f(...xs); }; // refused
type Rm_Ret<T> = T extends (...args: any[]) => infer R ? R : never; export const Rm_t: Rm_Ret<(a: string) => boolean> = 1; // refused
const Rm_later = { a: 1 }; export const Rm_u = (x: { a: number }): number[] => Object.values(x); // refused
export const Rm_v = (): number[] => { let l = { a: 1 }; return Object.values(l); }; // refused
export const Rm_w = (): number[] => { const { z } = { z: { a: 1 } }; return Object.values(z); }; // refused
const Rm_sp = { ...Rm_later }; export const Rm_x: number[] = Object.values(Rm_sp); // refused
enum Rm_N { A, B = 5 } export const Rm_y: number[] = Object.values(Rm_N); // refused
type Rm_L<T> = null | [T, Rm_L<T>]; export const Rm_z = (x: Rm_L<number>): Rm_L<string> => x; // refused
type Rm_A3 = { n: Rm_A3 | null }; type Rm_B3 = { n: Rm_B3 | null; s: string }; export const Rm_a2 = (x: Rm_B3): Rm_A3 => x; // refused
class Rm_C { m(): Rm_C { return this; } } class Rm_D extends Rm_C { override m(): Rm_D { return this; } y = 2; } export const Rm_b2 = (d: Rm_C): Rm_D => d; // refused
class Rm_E { m(x: Rm_E): void {} } class Rm_F extends Rm_E { y = 1; override m(x: Rm_F): void { x.y; } } // refused
const Rm_o2 = { f(): number { return this.a; }, a: 1 };
export const Rm_c2 = Rm_o2.f; // refused
export const Rm_d2: { f: () => number; a: number } = { a: 1, f() { return this.a; } }; // refused
export const Rm_e2 = { f(): string { return this.zz; } }; // refused
export const Rm_f2 = { a: 1, f(): number { return this.a; }, ...{ a: "s" } }; // refused
type Rm_Fn = { (x: number): string; tag: string }; export const Rm_g2: Rm_Fn = (x: number) => ""; // refused
export const Rm_h2 = (x: Rm_Fn | number): number => typeof x === "object" ? 1 : x; // refused
export function* Rm_i2(): Generator<number, string> { return 1; } // refused
export function* Rm_j3(): Generator<number, string> { yield 1; } // refused
export function* Rm_k2(): Generator<number, void, boolean> { const b: boolean = yield 1; } // refused
type Rn_Rep<N extends number, A extends unknown[] = []> = A["length"] extends N ? A : Rn_Rep<N, [...A, 0]>; export const Rn_a: Rn_Rep<3> = [0, 0]; // refused
export const Rn_b = (t: [number]): 1 => { t.push(1); return t.length; }; // refused
export const Rn_d = (x: string | null | undefined): number => x != null ? 0 : x.length; // refused
export const Rn_e = (x: string | null | number): number => x == 1 ? 0 : 1; // refused
export const Rn_f = (x: unknown): number => { if (x instanceof Map) { const n: number = x.get("a"); return n; } return 0; }; // refused
export const Rn_g = (x: unknown): void => { if (x instanceof Map) x.set(1, 2); }; // refused
export const Rn_h = async (): Promise<string> => { const r = await fetch("http://x"); const j = await r.json(); return j.a; }; // refused
type Ro_Res<T, E> = { ok: true; value: T } | { ok: false; error: E }; export const Ro_a = (r: Ro_Res<string, string>): Ro_Res<number, string> => r; // refused
export const Ro_b = (r: { value: number }): { value: never } => r; // refused
class Ro_Never { get x(): never { throw new Error("x"); } } export const Ro_c: number = new Ro_Never(); // refused
export const Ro_d = (r: { readonly x?: never }): number => r; // refused
export class Ro_e { constructor(public r: number) {} n = this.r; } // refused
export class Ro_f { g = (): number => this.r.length; m: number; r: string; constructor() { this.m = this.g(); this.r = "a"; } } // refused
export class Ro_g { g = (): string => this.r; constructor(public r: number) {} } // refused
class Ro_Bus<E extends Record<string, readonly unknown[]>> { on<K extends keyof E>(k: K, f: (...a: E[K]) => void): void {} } new Ro_Bus<{ a: [number] }>().on("a", (s: string) => {}); // refused
new Ro_Bus<{ a: [number] }>().on("b", () => {}); // refused
new Ro_Bus<{ a: number }>(); // refused
new Ro_Bus<{ a?: [number] }>(); // refused
class Ro_Held<E extends Record<string, number>> { constructor(readonly e: E) {} first(): number { return Object.values(this.e)[0] ?? 0; } } export const Ro_h = (x: { a: number }): Ro_Held<{ a: number }> => new Ro_Held<{ a: number }>(x); // refused
enum Ro_Dir { Up, Down } export const Ro_i: Record<Ro_Dir, string> = { [Ro_Dir.Up]: "u" }; // refused
export const Ro_j: "Up" = Ro_Dir[Ro_Dir.Down]; // refused
export const Ro_k = (n: number): string => Ro_Dir[n]; // refused
export const Ro_l = (r: Record<number, string>, n: number): string => r[n]; // refused
export const Ro_m = (r: Record<number, string>, n: number): void => { r[n] = 1; }; // refused
export const Ro_n: { get v(): number; set v(x: string) } = { get v() { return 1; }, set v(x) {} }; // refused
export const Ro_o: { get v(): number; set v(x: number) } = { get v() { return 1; } }; // refused
export const Ro_p = "ab".replace(/(a)|(b)/g, (_, a: string, b: string) => a + b); // refused
export const Ro_q = "ab".replace(/(x)?b/, (_, a: string) => a.trim()); // refused
export const Ro_r = "ab".replace(/[(](a)/, (_, a: string, b: string) => b.trim()); // refused
type Ro_Sch<T> = { parse(x: unknown): T }; type Ro_Inf<S> = S extends Ro_Sch<infer T> ? T : never; export const Ro_s: Ro_Inf<Ro_Sch<string>> = 1; // refused
export const Ro_t = (x: string | null): number => { if (x == null) { return x.length; } return 0; }; // refused
export const Rp_a = (...a: number): number => a; // refused
export const Rp_b = <T,>(...a: T): T => a; // refused
export type Rp_c = (...a: string) => void; // refused
export const Rp_d = <E extends { a: number }, K extends keyof E>(...a: E[K]): E[K] => a; // refused
class Rp_X { get v(): number { return 1; } set v(x: number) {} } export const Rp_e: Rp_X = { get v() { return 1; } }; // refused
export const Rp_f = (x: { a: number }): string => "b" in x ? x.b : ""; // refused
export const Rp_g = (x: { a: number }): void => { if ("b" in x) x.b = 1; }; // refused
type Rp_A = { t: "a"; n: number } | { t: "b" }; type Rp_Of<T extends Rp_A["t"]> = Extract<Rp_A, { t: T }>; export const Rp_h: Rp_Of<"a"> = { t: "b" }; // refused
export type Rp_i = Rp_Of<"c">; export const Rp_j: Rp_Of<"b"> = { t: "a", n: 1 }; // refused
class Rq_N { next: Rq_N | null = null; v = 1; }
export const Rq_a = (h: { h: Rq_N | null }): void => { for (let n = h.h; n; n = n.next) { n = n.next; } }; // refused
export const Rq_b = (h: { h: Rq_N | null }): void => { let n = h.h; const f = (): void => { n = null; }; for (; n; n = n.next) { f(); } }; // refused
export const Rq_c = { a: ["x"] } as const satisfies Record<"a", readonly number[]>; // refused
export const Rq_d: string[] = ({ a: ["x"] } as const satisfies Record<"a", readonly string[]>).a; // refused
type Rq_O = { port: number; tls?: boolean }; export const Rq_e = (b: boolean): Rq_O => ({ port: 1, ...(b ? {} : { tls: 1 }) }); // refused
export const Rq_f = (b: boolean): { port: number } => ({ port: 1, ...(b && { port: "x" }) }); // refused
export const Rq_g = (b: boolean): { x: number } => ({ ...(b ? { x: 1 } : {}) }); // refused
export const Rq_h = (o: { a: number }): { port: number } => ({ port: 1, ...o }); // refused
export const Rq_i: number[] = new Array<number>(3); // refused
export const Rq_j: number[] = new Array<number>(3).fill(0, 1); // refused
export const Rq_k: number[] = new Array(3).fill("a"); // refused
export const Rq_l = (u: unknown): { a: number } => ({ a: 1, ...(u && { a: "s" }) }); // refused
export const Rq_m = { get a(): number { return 1; }, f(): number { return this.a; }, ...{ a: "s" } }; // refused
class Rr_A { me(): this { return this; } } class Rr_B extends Rr_A { k = 1; }
export class Rr_C { me(): this { return new Rr_C(); } } // refused
export class Rr_D { me(o: this): this { return o; } } // refused
export class Rr_E extends Rr_A { override me(): Rr_E { return this; } } // refused
export class Rr_F extends Rr_A { all: Rr_F[] = []; first(): this { for (const a of this.all) return a.me(); return this; } } // refused
export const Rr_g = (x: Rr_A): Rr_B => x.me(); // refused
interface Rr_I { me(): this } export class Rr_H implements Rr_I { me(): Rr_H { return this; } } // refused
export const Rr_j: Rr_I & { k: number } = { k: 1, me: () => new Rr_A() }; // refused
const Rr_k = Symbol("k"), Rr_l = Symbol("l"), Rr_s = { [Rr_k]: 1, r: 1 };
export const Rr_m = Rr_s[Rr_l]; // refused
export const Rr_n: string = Rr_s[Rr_k]; // refused
export const Rr_o = (): object => { const Rr_k = Symbol("z"); return { [Rr_k]: 1, r: 1 }; }; // refused
let Rr_p = Symbol("p"); export const Rr_q = { [Rr_p]: 1, r: 1 }; // refused
const Rr_r = Symbol.for("k"); export const Rr_t = { [Rr_r]: 1, r: 1 }; // refused
export const Rr_u = ["x"]["[Symbol.iterator]"]; // refused
export const Rr_v: (x: string) => number = Math.abs; // refused
export const Rr_w = Promise.resolve; // refused
export const Rr_x = (Math: { x: number; abs(n: number): number }): ((n: number) => number) => Math.abs; // refused
export const Rs_b1 = (a: number[], i: number): void => { a[i] = 1; }; // refused
export const Rs_b2 = (a: number[], i: number): void => { if (i < a.length) { a.pop(); a[i] = 1; } }; // refused
export const Rs_b3 = (a: number[], i: number): void => { if (i < a.length) { i++; a[i] = 1; } }; // refused
export const Rs_b4 = (a: number[], b: number[], i: number): void => { if (i < b.length) a[i] = 1; }; // refused
export const Rs_b5 = (a: number[], i: number, f: () => void): void => { if (i < a.length) { f(); a[i] = 1; } }; // refused
export const Rs_b6 = (a: number[], i: number, f: () => number): void => { if (i < a.length) a[i] = f(); }; // refused
export const Rs_b7 = (a: number[], i: number): void => { if (i < a.length) a[i] = (a.pop(), a.pop(), 1); }; // refused
export const Rs_b8 = (a: number[], i: number): void => { if (i < a.length) { const i = 99; a[i] = 1; } }; // refused
export const Rs_b9 = (a: number[], i: number): void => { if (i < a.length) { const a: number[] = []; a[i] = 1; } }; // refused
export const Rs_c1 = (a: number[], i: number): (() => void) | null => i < a.length ? () => { a[i] = 1; } : null; // refused
export const Rs_c2 = (a: number[], i: number): void => { if (i < a.length) { a[i + 2] = 1; } }; // refused
export const Rs_c3 = (a: number[], i: number): void => { if (i <= a.length) { a[i + 1] = 1; } }; // refused
export const Rs_c4 = async (a: number[], i: number): Promise<void> => { if (i < a.length) { await null; a[i] = 1; } }; // refused
export const Rs_c5 = (a: number[], i: number): void => { if (i < a.length) { a.length = 0; a[i] = 1; } }; // refused
export const Rs_c6 = (a: number[], i: number, k: number): void => { if (i < a.length) { switch (k) { case 1: a.pop(); a.pop(); case 2: a[i] = 1; } } }; // refused
export const Rs_c7 = (a: number[], i: number): void => { if (i < a.length) { try { a.pop(); a.pop(); throw 1; } catch { a[i] = 1; } } }; // refused
export const Rs_c8 = (a: number[], i: number): void => { if (i < a.length) { try { a.pop(); a.pop(); } finally { a[i] = 1; } } }; // refused
export const Rs_c9 = (a: number[], i: number): void => { if (i < a.length) { for (let k = 0; k < 9; k++) { a[i] = 1; a.pop(); } } }; // refused
export const Rs_d1 = (a: number[], i: number): void => { if (a[i] !== undefined) { const k = Math.floor(i); a[k] = 1; } }; // refused
export const Rs_d2 = (a: number[], i: number): void => { if (i < a.length || i > 5) a[i] = 1; }; // refused
export const Rs_d3 = (a: number[], i: number): void => { if (i < a.length) { if (i > 2) { a.pop(); a.pop(); } a[i] = 1; } }; // refused
export const Rs_d4 = <T>(a: T[], i: number, g: (x: T | undefined) => x is T, v: T): void => { const x = a[i]; if (g(x)) a[i] = v; }; // refused
class Rs_P0 { n = 0; get a(): number[] { return this.n++ % 2 ? [] : [1, 2]; } f(i: number): void { if (i < this.a.length) this.a[i] = 1; } } export const Rs_d5 = Rs_P0; // refused
export const Rs_d6 = (a: number[], i: number): void => { if (i < a.length) { [1].forEach(() => { a.pop(); }); a[i] = 1; } }; // refused
export const Rs_d7 = (a: number[], i: number): void => { const n = a.length; a.pop(); a.pop(); if (i < n) a[i] = 1; }; // refused
export const Rs_d9 = (a: readonly number[], i: number): void => { if (i < a.length) a[i] = 1; }; // refused
export const Rs_e1 = (a: number[], i: number): void => { if (i < a.length) { const p = (x: unknown): x is string => { a.pop(); return typeof x === "string"; }; if (p(i)) return; a[i] = 1; } }; // refused
export const Rs_e2 = (a: number[], i: number): void => { if (i < a.length) { a[i - 1.5] = 1; a[i * 2] = 1; } }; // refused
export const Rs_e3 = (a: number[], i: number): void => { if (i < a.length) { const { length } = a; a.pop(); a.pop(); a[length] = 1; } }; // refused
export const Rs_e4 = (o: { a: number[] }, i: number): void => { if (i < o.a.length) { o.a = []; o.a[i] = 1; } }; // refused
export const Rs_e5 = (o: { a: number[] }, p: { a: number[] }, i: number): void => { if (i < o.a.length) { p.a = []; o.a[i] = 1; } }; // refused
export const Rs_e6 = (a: number[], i: number): void => { if (i < a.length) { const g = (): number => a.pop() ?? 0; a[i] = g() + g() + g(); } }; // refused
class Rs_Q0 { p = new Rs_P0(); f(i: number): void { if (i < this.p.a.length) this.p.a[i] = 1; } } new Rs_Q0().f(1); // refused
export const Rs_x1 = (a: number[], i: number): void => { if (i < a.length) { const g = (): number => a.pop() ?? 0; const z = g() + g() + g(); a[i] = z; } }; // refused
export const Rs_x2 = (a: number[], i: number): void => { if (i < a.length) { a[i] = a[i - 1] ?? (a.pop(), a.pop(), 0); } }; // refused
export const Rs_x3 = (a: number[], i: number, o: { [k: string]: number }): void => { if (i < a.length) { a.splice(0, 9); a[i] = 1; } }; // refused
export const Rs_x4 = (a: number[], i: number): void => { let b = a; if (i < b.length) { b = []; b[i] = 1; } }; // refused
export const Rs_x5 = (a: number[], i: number): void => { let b = a; const g = (): void => { b = []; }; if (i < b.length) { g(); b[i] = 1; } }; // refused
export const Rs_x6 = (a: number[], i: number): void => { if (i < a.length) { const n = i + 1; a[n] = 1; a.pop(); } else { a[i] = 1; } }; // refused
export const Rs_x7 = (a: number[], i: number, b: boolean): void => { const x = a[i]; if (b ? x : 1) a[i] = 1; }; // refused
export const Rs_x8 = (a: number[], i: number): void => { const x = a[i]; a.pop(); if (x !== undefined) a[i] = 1; }; // refused
export const Rs_x9 = (a: number[], i: number, j: number): void => { let k = i; if (k < a.length) { [k] = [99]; a[k] = 1; } }; // refused
export const Rs_y1 = (a: number[], i: number): void => { let k = i; if (k < a.length) { k += 7; a[k] = 1; } }; // refused
export const Rs_y2 = (a: number[], i: number): void => { if (i < a.length) { a.pop(), a.pop(); a[i] = 1; } }; // refused
export const Rs_y3 = (a: number[], i: number): void => { if (i < a.length) { if (a.pop() && a.pop()) a[i] = 1; } }; // refused
export const Rs_y4 = (a: number[], i: number): void => { if (i < a.length && a.pop() && a.pop()) a[i] = 1; }; // refused
export const Rs_y5 = (a: number[], i: number): void => { if (i < a.length) { const t = `${a.pop()}${a.pop()}`; a[i] = t.length; } }; // refused
export const Rs_y6 = (a: number[], i: number): void => { if (i < a.length) { a.pop() ?? a.pop(); a[i] = 1; } }; // refused
export const Rs_y7 = (a: number[], i: number): void => { if (i < a.length) { const { pop } = { pop: a.pop() }; a.pop(); a[i] = pop ?? 1; } }; // refused
export const Rs_y8 = (a: number[], i: number): void => { a[i < a.length ? i : i] = 1; }; // refused
export const Rs_y9 = (a: number[], i: number): void => { if (i < a.length) while (a.length > 0) { a.pop(); a[i] = 1; } }; // refused
export const Rs_z1 = (a: number[], i: number): void => { for (; i < a.length; a.pop(), a[i] = 1) { a.pop(); a.pop(); } }; // refused
interface Rt_Boxa<X> { map<U>(f: (x: X) => U): Rt_Boxa<U>; get(): X }
export const Rt_g1 = <U>(b: Rt_Boxa<U>): Rt_Boxa<string> => b.map<string>(x => x); // refused
export const Rt_g2 = <U>(b: Rt_Boxa<U>): Rt_Boxa<string> => b.map((x): string => x); // refused
const Rt_ga = <X>(x: X) => <U>(u: U): X => x; export const Rt_g3 = <U>(v: U): string => Rt_ga(v)("a"); // refused
type Rt_Ha = <T>(y: T) => T; export const Rt_g4 = <T>(x: T): void => { const k = (y: T): T => y; const h: Rt_Ha = k; h("a"); }; // refused
export const Rt_g5 = <U>(b: Rt_Boxa<U>): U => b.map(x => 1).get(); // refused
class Rt_Wa<X> { constructor(readonly x: X) {} on<U>(u: U): X { return this.x; } } export const Rt_g6 = <U>(w: Rt_Wa<U>): string => w.on("s"); // refused
const Rt_mka = <X>(x: X): { m<U>(u: U): X } => ({ m: u => x }); export const Rt_g7 = <U>(v: U): string => Rt_mka(v).m("a"); // refused
type Rt_Faa<X> = <U>(u: U) => X; export const Rt_g8 = <U>(f: Rt_Faa<U>): string => f("a"); // refused
export const Rt_g9 = <T>(x: T): (<T>(y: T) => T) => y => x; // refused
type Rt_Hb = <T>(y: T) => T;
export const Rt_f1 = <T>(x: T): Rt_Hb => (y) => x; // refused
export const Rt_f2 = <T>(x: T): Rt_Hb => <U>(y: U): U => x; // refused
export const Rt_f3 = <T>(x: T): Rt_Hb => { const h: Rt_Hb = y => x; return h; }; // refused
interface Rt_Gb { g<T>(y: T): T } export const Rt_f4 = <T>(x: T): Rt_Gb => ({ g: y => x }); // refused
export function Rt_f5<T>(x: T): Rt_Hb { return function (y) { return x; }; } // refused
class Rt_Kb<T> { constructor(private x: T) {} h(): Rt_Hb { return y => this.x; } } export const Rt_f6 = Rt_Kb; // refused
interface Rt_Lb<T> { m(f: <T>(y: T) => T, x: T): T } export const Rt_f7: Rt_Lb<number> = { m: (f, x) => f("a") }; // refused
type Rt_Mb<T> = { k: T; h: <T>(y: T) => T }; export const Rt_f8 = <T>(k: T): Rt_Mb<T> => ({ k, h: y => k }); // refused
