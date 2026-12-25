// Every type here holds, and the program runs: it prints "holds" and throws nowhere.
type Json = string | number | boolean | null | Json[] | { readonly [key: string]: Json };
type Shape = { kind: "circle"; r: number } | { kind: "square"; side: number };
interface Named {
  readonly name: string;
}
interface Aged extends Named {
  readonly age: number;
}

function sure(ok: boolean, what: string): void {
  if (!ok) throw new Error(what);
}
function area(s: Shape): number {
  if (s.kind === "circle") return s.r * s.r;
  return s.side * s.side;
}
function depth(v: Json): number {
  if (typeof v !== "object" || v === null) return 0;
  return Array.isArray(v) ? 1 : 2;
}
function first<T>(xs: readonly T[], otherwise: T): T {
  for (const x of xs) return x;
  return otherwise;
}
function sum(xs: Iterable<number>): number {
  let total = 0;
  for (const x of xs) total += x;
  return total;
}
function greet(who?: Named): string {
  return "hi " + (who?.name.toUpperCase() ?? "you");
}
const isText = (v: unknown): v is string => typeof v === "string";
const only = <T,>(v: T | undefined, fail: string): T => {
  if (v === undefined) throw new Error(fail);
  return v;
};
function parsed(text: string): number | string {
  try {
    const v = JSON.parse(text);
    if (isText(v)) return v.length;
    return typeof v === "number" ? v : "other";
  } catch {
    return "bad";
  }
}

const people: readonly Aged[] = [{ name: "Ada", age: 36 }, { name: "Bo", age: 7 }];
const named: readonly Named[] = people;
const byName = new Map(people.map((p) => [p.name, p] as const));
const adults = people.filter((p) => p.age > 17).map((p) => p.name);
const texts = [1, "a", undefined, "b"].filter((v) => typeof v === "string");
const [left, right] = "a=b".split("=");
const { name, age } = only(byName.get("Bo"), "no Bo");
const totals: Record<string, number> = {};
for (const p of people) totals[p.name] = p.age;

sure(area({ kind: "circle", r: 2 }) + area({ kind: "square", side: 3 }) === 13, "area");
sure(depth([1, [2]]) === 1 && depth({ a: null }) === 2 && depth("x") === 0, "depth");
sure(first([4, 5], 0) === 4 && first<string>([], "none") === "none", "first");
sure(sum([1, 2, 3]) === 6 && sum(new Set([1, 1])) === 1, "sum");
sure(greet() === "hi you" && greet(people[0]) === "hi ADA", "greet");
sure(parsed('"abc"') === 3 && parsed("7") === 7 && parsed("{") === "bad", "parsed");
sure(adults.join() === "Ada" && texts.join("") === "ab" && named.length === 2, "lists");
sure(left === "a" && right === "b" && name === "Bo" && age === 7, "patterns");
sure(JSON.stringify(Object.keys(totals).length) === "2", "totals");
type Step = { k: "go"; by: number } | { k: "say"; text: string } | { k: "stop" };
function told(step: Step): string {
  switch (step.k) {
    case "go": return String(step.by);
    case "say": return step.text;
    case "stop": return "stop";
  }
}
function sort(x: string | number | boolean): string {
  switch (typeof x) {
    case "string": return x;
    case "number": case "boolean": return String(x);
    default: { const none: never = x; return none; }
  }
}
function rank(k: "a" | "b"): number {
  let r = 0;
  switch (k) { case "a": r = 1; break; case "b": r = 2; }
  return r;
}
let pairs = 0;
outer: for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) { if (j === 1) continue outer; pairs++; }
sure(told({ k: "go", by: 2 }) + told({ k: "say", text: "x" }) + told({ k: "stop" }) === "2xstop", "switch by a field");
sure(sort("s") + sort(1) + sort(true) === "s1true" && rank("b") === 2 && pairs === 3, "switch and labels");
const wait = (ms: number): Promise<void> => new Promise<void>((done) => { setTimeout(() => done(), ms); });
async function one(n: number): Promise<number> { await wait(1); return n; }
async function two(n: number): Promise<number> { return one(n + 1); }
async function pick<T>(xs: readonly T[], at: number): Promise<T | undefined> { await null; return xs[at]; }
const nested: Promise<number> = one(1).then((v) => one(v + 1));
function* count(to: number): Generator<number> { for (let i = 0; i < to; i++) yield i; yield* [7, 8]; }
let low = 1; let high = 2; let word = "";
[low, high] = [high, low];
const whole = { x: 1, y: "s", z: true };
({ y: word } = whole);
const { x: only1, ...more } = whole;
let unset: number | undefined;
const filled: number = (unset ??= 7);
function side(q: { p: number } | { r: string }): string { if (!("p" in q)) return q.r; return "p"; }
sure(low === 2 && high === 1 && word === "s" && only1 === 1 && more.y === "s" && filled === 7 && side({ r: "r" }) === "r", "patterns that assign");
sure([...count(2)].join() === "0,1,7,8", "generators");
async function later(): Promise<void> {
  const [i, s] = await Promise.all([one(1), pick(["u"], 0)]);
  const all: number[] = await Promise.all([1, 2].map((k) => two(k)));
  let sum = 0;
  for await (const v of [one(5)]) sum += v;
  let caught = "";
  try { await Promise.reject("no"); } catch (e) { caught = typeof e; }
  sure(i === 1 && s === "u" && all.join() === "2,3" && await nested === 2 && sum === 5 && caught === "string", "promises");
}
interface Solid { area(): number; readonly name: string }
abstract class Base implements Solid {
  readonly name: string;
  protected scale = 1;
  constructor(name: string) { this.name = name; }
  area(): number { return 0; }
  grown(by: number): Base { this.scale = this.scale * by; return this; }
}
class Block extends Base {
  static made = 0;
  static of(side: number): Block { Block.made += 1; return new Block(side); }
  #side: number;
  constructor(side: number) { super("square"); this.#side = side; }
  area(): number { return this.#side * this.#side * this.scale; }
  same(o: Block): boolean { return this.#side === o.#side; }
  get double(): number { return this.#side * 2; }
}
class Disc extends Base { constructor(private readonly r: number, public tag = "c") { super("circle"); } area(): number { return 3 * this.r * this.r; } said(): string { return super.area() + this.tag; } }
class Stack<T> {
  private readonly items: T[] = [];
  last?: T;
  push(x: T): number { this.items.push(x); this.last = x; return this.items.length; }
  *all(): Generator<T> { yield* this.items; }
  map<U>(f: (x: T) => U): Stack<U> { const s = new Stack<U>(); for (const x of this.items) s.push(f(x)); return s; }
  async size(): Promise<number> { await null; return this.items.length; }
}
const solids: Solid[] = [Block.of(3), new Disc(1)];
const pile = new Stack<number>();
pile.push(1);
pile.push(2);
function which(x: Block | string): string { return x instanceof Block ? "block" + x.double : x; }
sure(solids.map((x) => x.area()).join() === "9,3" && new Block(2).grown(3).area() === 12 && new Disc(2).said() === "0c", "classes that extend");
sure([...pile.map((n) => "n" + n).all()].join() === "n1,n2" && pile.last === 2 && Block.made === 1, "generic classes");
sure(which(new Block(2)) === "block4" && which("t") === "t" && new Block(1).same(new Block(1)), "private names");
enum Hue { Red, Green = 5, Blue, Name = "n", Neg = -2, Bit = 1 << 3 }
function hue(c: Hue): string { switch (c) { case Hue.Red: return "r"; case Hue.Green: return "g"; case Hue.Blue: return "b"; case Hue.Name: case Hue.Neg: case Hue.Bit: return "x"; } }
function pickOne(a: number): number; function pickOne(a: string, b?: string): string;
function pickOne(a: number | string, b?: string): number | string { return typeof a === "number" ? a + 1 : a + (b ?? "-"); }
function mustText(x: unknown): asserts x is string { if (typeof x !== "string") throw new Error("no"); }
const anything: unknown = "hey"; mustText(anything); const size: number = anything.length;
type Maybe<T> = { [K in keyof T]?: T[K] }; type Fixed<T> = { readonly [K in keyof T]: T[K] }; type Flags<K extends string> = { [P in K]: boolean };
type ItemOf<T> = T extends readonly (infer U)[] ? U : never; type Out<F> = F extends (...a: never[]) => infer R ? R : never; type NotNull<T> = T extends null | undefined ? never : T;
const part: Maybe<{ a: number; b: string }> = { a: 1 }; const flags: Flags<"x" | "y"> = { x: true, y: false };
const three: ItemOf<number[]> = 3; const text: NotNull<string | null> = "s"; const four: Out<() => number> = 4;
abstract class Animal { abstract sound(): string; protected abstract legs(): number; said(): string { return this.sound() + this.legs(); } }
class Dog extends Animal { sound(): string { return "woof"; } protected legs(): number { return 4; } }
const pet: Animal = new Dog();
sure(hue(Hue.Blue) === "b" && Hue.Blue === 6 && Hue.Bit === 8 && pickOne(1) === 2 && pickOne("a", "b") === "ab" && size === 3, "enums and overloads");
sure(part.b === undefined && flags.x && three + four === 7 && text === "s" && pet.said() === "woof4", "types made of types, abstract classes");
class Temp {
  private c = 0;
  static #n = 1;
  get f(): number { return this.c * 2; }
  set f(v: number) { this.c = v / 2; }
  static get n(): number { return Temp.#n; }
  static set n(v: number) { Temp.#n = v; }
}
const temp = new Temp();
temp.f = 10;
temp.f += 2;
Temp.n = 4;
type OneOrTwo = [number, string?];
const lone: OneOrTwo = [1];
const both: OneOrTwo = [1, "x"];
const [loneNumber, loneText] = lone;
const second = (x: OneOrTwo): string => x[1] ?? "none";
sure(temp.f === 12 && Temp.n === 4, "setters");
sure(loneNumber === 1 && loneText === undefined && second(lone) + second(both) === "nonex", "optional items of a tuple");
function areaOf(w: number): number {
  type Side = { readonly w: number };
  interface Named { name: string }
  enum Kind { A, B }
  class Sq implements Named { name = "sq"; constructor(private readonly s: Side) {} size(): number { return this.s.w * this.s.w * w; } }
  class Big extends Sq { size(): number { return super.size() + Kind.B; } }
  const q: Sq = new Big({ w });
  return q.size() + q.name.length;
}
const inArrow = (n: number): number => { class C { v: number = n; } type T = number; const t: T = new C().v; return t; };
class Maker { make(): string { class In { t = "in"; } if (this) { type S = string; const s: S = new In().t; return s; } return ""; } }
function once<T>(x: T): T; function once<T>(x: T, more: true): T[];
function once<T>(x: T, more?: true): T | T[] { return more === undefined ? x : [x, x]; }
async function fetched(id: number): Promise<number>; async function fetched(id: string): Promise<string>;
async function fetched(id: number | string): Promise<number | string> { return id; }
sure(areaOf(2) === 11 && inArrow(4) === 4 && new Maker().make() === "in", "types and classes inside functions");
sure(once(1) === 1 && once(1, true).join() === "1,1", "generic overloads");
fetched("a").then((s: string) => { sure(s === "a", "async overloads"); });
namespace Geo {
  export const unit: number = 1;
  const hidden: number = 2;
  export type Point = { readonly x: number; readonly y: number };
  export interface Named { name: string }
  export enum Axis { X, Y }
  export class Spot implements Named { name: string = "spot"; at(p: Point): number { return p.x + hidden; } }
  export function two(): number { return unit + 1; }
  export namespace Deep { export function three(): number { return two() + 1; } }
}
namespace Types { export type Only = string; }
const spotAt: Geo.Point = { x: 1, y: 2 };
const spot: Geo.Spot = new Geo.Spot();
const onlyText: Types.Only = "o";
sure(Geo.unit + Geo.two() + Geo.Deep.three() === 6 && spot.at(spotAt) === 3 && Geo.Axis.Y === 1 && onlyText + spot.name === "ospot", "namespaces");
class NotFound extends Error {
  readonly id: string;
  constructor(id: string) { super("no " + id); this.name = "NotFound"; this.id = id; }
  said(): string { return this.message + "/" + this.id; }
}
class Plain extends Error {}
class Coded extends NotFound { code: number = 404; }
let thrown = "";
try { throw new NotFound("x"); } catch (e) { if (e instanceof NotFound) thrown = e.said() + " " + e.name; }
const coded = new Coded("q");
const plain: Error = new Plain("plain", { cause: 1 });
sure(thrown === "no x/x NotFound" && coded.code === 404 && coded.said() === "no q/q" && plain.message === "plain" && plain.cause === 1, "classes that extend Error");
function templated(): string {
  const said: string[] = [];
  type Route = "/" | `/products/${number}` | `/shop/${string}`;
  type Size = "s" | "m"; type Side = `${Size}-${"left" | "right"}`;
  type Tagged<T extends string> = `<${T}>`;
  const go = (r: Route): string => r;
  const id: number = 7;
  const side = (s: Size): Side => `${s}-left`;
  const tag: Tagged<"a"> = "<a>";
  const any1: `${string}-x-${string}` = "a-b-x-c";
  const up: string = go("/products/12").toUpperCase();
  const narrowed = (r: Route): number => { if (r === "/") return 0; return r.length; };
  said.push([go("/"), go(`/products/${id}`), go("/shop/a/b"), side("m"), tag, any1, up, narrowed("/products/1")].join(" "));
  return said.join("|");
}
function restItems(): string {
  const said: string[] = [];
  type Row = readonly [string, ...number[]];
  type Args = [string, number?, ...boolean[]];
  const r: Row = ["a", 1, 2];
  const only: Row = ["b"];
  const [name, first, ...others] = r;
  const f: number | undefined = first; const o: number[] = others;
  const a1: Args = ["x"]; const a2: Args = ["x", 1]; const a3: Args = ["x", 1, true, false];
  const third: number | undefined = r[2];
  let n = 0; for (const x of r) if (typeof x === "number") n += x;
  const wide: readonly (string | number)[] = r;
  const empty: [...string[]] = [];
  said.push([r.length, only.length, name, f, o.length, a1.length, a2.length, a3.length, third, n, wide.length, empty.length].join(" "));
  type F = (...a: [string, ...number[]]) => string;
  const join: F = (x, ...ns) => x + ns.length;
  function two(...a: [string, number]): string { const [x, y] = a; return x + y; }
  const fs: readonly F[] = [join, (x: string) => x];
  said.push([join("a", 1, 2), two("b", 3), fs.length].join(" "));
  return said.join("|");
}
type Getters<T> = { [K in keyof T as `get${Capitalize<K & string>}`]: () => T[K] };
type Without<T, D> = { [K in keyof T as Exclude<K, D>]: T[K] };
type First<T> = T extends readonly [infer H extends string, ...unknown[]] ? H : "none";
type Param<T> = T extends `/${string}/${infer R}` ? R : never;
type Mould<T> = new (n: number) => T;
interface Boxed<T = string, U = T> { v: T; u: U }
class Tally { static start: number = 2; static twice: number = 0; readonly n: number; constructor(n: number) { this.n = n; } static { Tally.twice = Tally.start * 2; } }
function demand(x: unknown, why: string): asserts x { if (!x) throw new Error(why); }
function reshaped(): string {
  const said: string[] = [];
  const g: Getters<{ name: string; age: number }> = { getName: () => "ann", getAge: () => 7 };
  const w: Without<{ a: number; b: string }, "a"> = { b: "b" };
  const f1: First<["x", 1]> = "x"; const f2: First<[1, "x"]> = "none";
  const id: Param<"/products/7"> = "7";
  said.push([g.getName(), g.getAge(), w.b, f1, f2, id].join(" "));
  const long = (s: string | null): number => { demand(s, "none"); return s.length; };
  const make = <T,>(m: Mould<T>, n: number): T => new m(n);
  const t: InstanceType<typeof Tally> = make(Tally, 5);
  said.push([long("four"), t.n, Tally.twice].join(" "));
  const add = (a: string, b: number, c?: boolean): string => a + b + (c === true ? "!" : "");
  const args: Parameters<typeof add> = ["a", 1]; const more: [string, number, boolean] = ["b", 2, true];
  const r: ReturnType<typeof add> = add(...more);
  const opt = (...a: [string, number?]): string => a[0] + (a[1] ?? "-");
  const table = { a: 1, b: "x" } satisfies Record<string, string | number>;
  const one: number = table.a; const both: ("a" | "b") & ("b" | "c") = "b";
  const b1: Boxed = { v: "v", u: "u" }; const b2: Boxed<number> = { v: 1, u: 2 };
  const up: Uppercase<"get" | "post"> = "GET"; const down: Uncapitalize<"Ab"> = "ab"; const text: Extract<string | number, string> = "t";
  said.push([args.length, r, opt("o"), opt("p", 1), one, both, b1.u, b2.u, up, down, text].join(" "));
  return said.join("|");
}
const heard: string[] = [];
function logged<This, Args extends unknown[], R>(f: (this: This, ...args: Args) => R, c: ClassMethodDecoratorContext<This, (this: This, ...args: Args) => R>): (this: This, ...args: Args) => R {
  return function (this: This, ...args: Args): R { heard.push("call " + String(c.name)); return f.call(this, ...args); };
}
function plus(n: number): (_: undefined, c: ClassFieldDecoratorContext<object, number>) => (v: number) => number { return () => (v: number): number => v + n; }
function clamped<This>(t: ClassAccessorDecoratorTarget<This, number>, c: ClassAccessorDecoratorContext<This, number>): ClassAccessorDecoratorResult<This, number> {
  return { get(this: This): number { return t.get.call(this); }, set(this: This, v: number): void { t.set.call(this, v > 10 ? 10 : v); } };
}
function kept<C>(_: C, c: ClassDecoratorContext<C>): undefined { heard.push(c.name ?? "?"); c.addInitializer(function () { heard.push("done"); }); }
function twice<T>(f: (this: T) => number, c: ClassGetterDecoratorContext<T, number>): (this: T) => number { return function (this: T): number { return f.call(this) * 2; }; }
@kept class Decked {
  @plus(1) @plus(10) x: number = 2;
  @clamped accessor z: number = 3;
  accessor plain: string = "p";
  @logged m(n: number, s: string): string { return s + n * this.x; }
  @twice get g(): number { return this.x; }
  @logged static make(): Decked { return new Decked(); }
  @((f, c) => { heard.push(c.kind); }) quiet(): void {}
}
function decorated(): string {
  const a = Decked.make(); a.z = 40; a.plain += "q";
  const m: { m(n: number, s: string): string } = a;
  return [m.m(3, "k"), a.z, a.g, a.plain].join(" ") + "|" + heard.join();
}
function sumOf(this: { by: number }, n: number, m: number = 1): number { return (n + m) * this.by; }
function passed<Args extends unknown[], R>(f: (...args: Args) => R, ...args: Args): R { return f(...args); }
function later1<A extends unknown[]>(f: (n: number, ...a: A) => string): (...a: A) => string { return (...a: A): string => f(1, ...a); }
function bound(): string {
  const by3 = { by: 3, sumOf }; const add = (n: number, m: number): number => n + m;
  const f: (s: string) => string = later1((n: number, s: string): string => s + n);
  return [by3.sumOf(1), sumOf.call({ by: 2 }, 1, 2), sumOf.apply({ by: 2 }, [4]), sumOf.bind({ by: 5 })(1), passed(add, 3, 4), f("x"), passed((): string => "none")].join(" ");
}
async function* counted(n: number): AsyncGenerator<number> { for (let i = 0; i < n; i++) yield Promise.resolve(i); }
async function* doubled(): AsyncGenerator<number, void, unknown> { yield* counted(3); for await (const x of counted(3)) yield x * 2; yield* [9]; }
async function streamed(): Promise<string> { const said: number[] = []; for await (const x of doubled()) said.push(x); return said.join(" "); }
sure(templated() === "/ /products/7 /shop/a/b m-left <a> a-b-x-c /PRODUCTS/12 11", "template types");
sure(restItems() === "3 1 a 1 1 1 2 4 2 3 3 0|a2 b3 2", "the rest of a tuple");
sure(reshaped() === "ann 7 b x none 7|4 5 4|2 b2! o- p1 1 b u 2 GET ab t", "types made of types");
sure(decorated() === "k39 10 26 pq|method,Decked,done,call make,call m", "decorators");
sure(bound() === "6 6 10 10 7 x1 none", "functions with this");
streamed().then((t) => { sure(t === "0 1 2 0 2 4 9", "async generators"); });
later().then(() => { return pile.size(); }).then((n) => { sure(n === 2, "async methods"); console.log("holds"); });
function written1(a: { z: number }): number { a.z = 40; return a.z; }
function known1(a: number | string): number { return typeof a === "number" ? a + 1 : a.length; }
sure(written1({ z: 1 }) + known1("ab") === 42 && [passed((): string => "none")][0] === "none", "a field write leaves the name as it was");
class Cased<T> { readonly v: T; constructor(v: T) { this.v = v; } }
class NumBoxed extends Cased<number> { twice(): number { return this.v * 2; } }
class PairBoxed<A> extends Cased<A[]> { count(): number { return this.v.length; } }
class Late { static n: number; static s: string; static { Late.n = 3; Late.s = "s"; } }
const Held = class extends Cased<string> { readonly more: number = 2; };
class Line { readonly n: number; constructor(n: number) { this.n = n; } *[Symbol.iterator](): Generator<number, void, unknown> { for (let i: number = 0; i < this.n; i++) yield i; } }
abstract class Kinded { abstract readonly kind: "round" | "flat"; isRound(): this is Rounded { return this instanceof Rounded; } shown(): string { return "is " + this.kind; } }
class Rounded extends Kinded { #b: number = 1; readonly kind: "round" = "round"; r(): number { return this.#b; } }
class Flat extends Kinded { constructor(readonly kind: "flat") { super(); } }
const kinded: Kinded = new Rounded();
sure(new NumBoxed(4).twice() === 8 && new PairBoxed(["a", "b"]).count() === 2 && Late.n + Late.s === "3s" && new Held("ab").v.length + new Held("a").more === 4, "constructors that are inherited, static blocks, class values");
sure([...new Line(3)].length + new Set(new Line(2)).size === 5 && (kinded.isRound() ? kinded.r() : 0) === 1 && new Flat("flat").shown() === "is flat", "iterable classes, predicates of this, abstract fields");
class Wide { readonly k: string | number = 1; m(): string | number { return 1; } }
class Narrow extends Wide { readonly k: string = "b"; m(): string { return "c"; } }
const narrow: Wide = new Narrow();
sure(new Narrow().k.length + new Narrow().m().length === 2 && narrow.m() === "c", "narrower members in a subclass");
class Counts extends Map<string, number> { readonly by: number = 2; bump(k: string): number { const n = (this.get(k) ?? 0) + this.by; this.set(k, n); return n; } }
class Tags<T> extends Set<T> { first(): T | undefined { for (const x of this) return x; return undefined; } }
const counts = new Counts(); counts.bump("a");
function totalOf(m: Map<string, number>): number { let t: number = 0; for (const [, v] of m) t += v; return t; }
abstract class Got { abstract get k(): string; abstract get w(): number; abstract set w(v: number); len(): number { return this.k.length + this.w; } }
class Given extends Got { #w: number = 1; get k(): string { return "abc"; } get w(): number { return this.#w; } set w(v: number) { this.#w = v; } }
const given = new Given(); given.w = 5;
sure(counts.bump("a") === 4 && totalOf(counts) === 4 && [...counts].length === 1 && new Tags(["x"]).first() === "x" && given.len() === 8, "classes that extend Map and Set, abstract accessors");
type PathB = { c: string; n?: number };
type PathA = { b?: PathB; k: string | number; xs: readonly number[]; d: { kind: "x"; v: number } | { kind: "y"; w: string } };
const path_a: PathA = { b: { c: "hey", n: 2 }, k: "s", xs: [1], d: { kind: "x", v: 7 } };
const path_out: (string | number)[] = [];
if (path_a.b) path_out.push(path_a.b.c.length);
if (path_a.b?.n !== undefined) path_out.push(path_a.b.n + 1);
if (typeof path_a.k === "string") { path_out.push(path_a.k.toUpperCase()); }
if (path_a.d.kind === "x") path_out.push(path_a.d.v);
const path_f = (x: PathA): number => { if (!x.b) return 0; const t: string = x.b.c; if (x.b.n === undefined) return 1; return x.b.n + t.length; };
class PathQ { private p: { n: number } | null = null; #z: string | undefined = undefined; set(): void { this.p = { n: 3 }; this.#z = "zz"; } get(): number { if (this.p === null) return 0; return this.p.n; } z(): number { return this.#z ? this.#z.length : 0; } }
const path_q = new PathQ(); path_out.push(path_q.get()); path_q.set(); path_out.push(path_q.get(), path_q.z(), path_f(path_a));
const path_lab = (x: PathA): number => { outer: { if (x.k === 1) break outer; } return x.b && x.b.n ? x.b.n : 0; };
path_out.push(path_lab(path_a));
const path_c = (x: { t?: string[] }): number => x.t ? x.t.length : 0; path_out.push(path_c({ t: ["a"] }));
const path_w = (x: { next: { v: number } | null }): number => { while (x.next !== null) { const v = x.next.v; x.next = null; return v; } return 0; }; path_out.push(path_w({ next: { v: 9 } }));
sure(path_out.join(" ") === "3 3 S 7 0 3 2 5 2 1 9", "fields narrowed by their path");
const keyBy = <T, K extends keyof T>(xs: readonly T[], k: K): Map<T[K], T> => new Map(xs.map((x) => [x[k], x] as const));
const keyGot = keyBy([{ id: 1, n: "a" }], "id"); const keyG1: { id: number; n: string } | undefined = keyGot.get(1);
type KeyUser = { id: number; name: string };
const keyPick = <K extends keyof KeyUser>(u: KeyUser, k: K): KeyUser[K] => u[k];
const keyNm: string = keyPick({ id: 1, name: "x" }, "name"); const keyIdn: number = keyPick({ id: 5, name: "x" }, "id");
const keyBoth = (u: KeyUser, k: keyof KeyUser): string | number => u[k];
const keyWide = <K extends keyof KeyUser>(u: KeyUser, k: K): string | number => u[k];
const keyPut = <K extends keyof KeyUser>(u: KeyUser, k: K, v: KeyUser[K]): void => { u[k] = v; };
const keyU1: KeyUser = { id: 1, name: "x" }; keyPut(keyU1, "name", "zed"); keyPut(keyU1, "id", 4);
type KeyEv = { click: { x: number }; key: { code: string } };
class KeyBus<M> {
  private readonly hs: { -readonly [K in keyof M]?: ((e: M[K]) => void)[] } = {};
  on<K extends keyof M>(k: K, h: (e: M[K]) => void): void { (this.hs[k] ??= []).push(h); }
  emit<K extends keyof M>(k: K, e: M[K]): void { this.hs[k]?.forEach((h) => h(e)); }
}
const keyBus = new KeyBus<KeyEv>(); let keySeen: string = ""; keyBus.on("click", (e) => { keySeen += e.x; }); keyBus.on("key", (e) => { keySeen += e.code; }); keyBus.emit("click", { x: 1 }); keyBus.emit("key", { code: "z" });
type KeyDeep<T> = { [K in keyof T]?: T[K] extends object ? KeyDeep<T[K]> : T[K] };
type KeyCfg = { a: { b: number; c: string }; d: boolean }; const keyP: KeyDeep<KeyCfg> = { a: { b: 1 } };
const keyPlucked = <T, K extends keyof T>(xs: readonly T[], k: K): T[K][] => xs.map((x) => x[k]);
const keyHas = <T extends { id: number }>(xs: readonly T[], id: number): T | undefined => xs.find((x) => x.id === id);
sure([keyG1?.n, keyNm, keyIdn, keyBoth(keyU1, "id"), keyWide(keyU1, "name"), keySeen, keyP.a?.b, keyPlucked([{ a: 1 }, { a: 2 }], "a").join("+"), keyHas([{ id: 1, z: 2 }], 1)?.z].join(" ") === "a x 5 4 zed 1z 1 1+2 2", "keys and fields of a type that is not known yet");
type Let_N = { v: number; next: Let_N | null };
const Let_da = (b: boolean): number => { let m: string; if (b) m = "aa"; else m = "b"; return m.length; };
const Let_chain: Let_N = { v: 1, next: { v: 2, next: null } };
const Let_total = (h: Let_N): number => { let c: Let_N | null = h; let t = 0; while (c) { t += c.v; c = c.next; } return t; };
const Let_first = (s: string | undefined): string => { let x: string | undefined = s; if (!x) x = "none"; return x; };
const Let_rx = (s: string): number => { const re = /(\d)/g; let m: RegExpMatch | null; let n = 0; while ((m = re.exec(s)) !== null) n += m.index; return n; };
class Let_L { private p: { n: number } | undefined; get(): number { if (!this.p) this.p = { n: 4 }; return this.p.n; } }
const Let_par = (a: string | number): number => { if (typeof a === "number") a = String(a); return a.length; };
const Let_lp = (xs: number[]): number => { let best: number | undefined; for (const x of xs) { if (best === undefined || x > best) best = x; } return best === undefined ? 0 : best; };
const Let_cal = (s: string | null): number => { let q = s; if (q === null) return 0; Let_first("a"); return q.length; };
const Let_wn = (): number => { let i: string | undefined; while (i === undefined) { i = "abc"; } return i.length; };
function* Let_gen(h: Let_N): Generator<number> { let c: Let_N | null = h; while (c) { yield c.v; c = c.next; } }
sure([Let_total(Let_chain), Let_first(undefined), Let_rx("a1b2"), new Let_L().get(), Let_par(123), Let_lp([1, 5, 2]), Let_cal("four"), Let_wn(), [...Let_gen(Let_chain)].length, Let_da(true), Let_da(false)].join(" ") === "3 none 4 4 3 5 4 3 2 2 1", "let variables narrowed where nothing can change them");
type Js_ = string | number | boolean | null | Js_[] | { [k: string]: Js_ };
const js_depth = (j: Js_): number => { if (Array.isArray(j)) return 1 + Math.max(0, ...j.map(js_depth)); if (j !== null && typeof j === "object") return 1 + Math.max(0, ...Object.values(j).map(js_depth)); return 0; };
const js_lists = new Map<string, number[]>(); const js_add = (k: string, v: number): number => { const l = js_lists.get(k) ?? []; l.push(v); js_lists.set(k, l); return l.length; };
function js_def<T>(x: T | undefined | null): x is T { return x !== undefined && x !== null; }
const js_key = "dyn"; const js_got = { a: 1, get b() { return this.a + 1; }, [js_key]: 7 };
type Js_shape = { kind: "circle"; r: number } | { kind: "sq"; s: number }; const js_rest = ({ kind, ...rest }: Js_shape): string => kind + Object.keys(rest).length;
enum Js_bits { A = 1 << 0, B = 1 << 1, AB = A | B }
class Js_list { private n: number = 0; push(): this { this.n += 1; return this; } get size(): number { return this.n; } }
sure([js_depth({ a: [1, [2]] }), js_add("a", 1), js_add("a", 2), [1, undefined, 2].filter(js_def).reduce((a, b) => a + b, 0), js_got.b, js_got.dyn, js_rest({ kind: "sq", s: 1 }), Js_bits.AB, new Js_list().push().push().size].join(" ") === "3 1 2 3 2 7 sq1 3 2", "arrows that call themselves, getters in objects, guards given to filter");
namespace Rd_Geo { export const pi = 3; const hid = 1; export function two(): number { return pi * 2 + hid; } export interface P { x: number } }
namespace Rd_Geo { export const e = 2; export const f = (): number => Rd_Geo.pi + Rd_Geo.two() + e; export type Q = P & { y: number }; }
const Rd_gp: Rd_Geo.Q = { x: Rd_Geo.two() + Rd_Geo.e, y: Rd_Geo.f() };
type Rd_Shape = { kind: "circle"; r: number } | { kind: "sq"; s: number };
const Rd_area = (s: Rd_Shape): number => { const { kind } = s; if (kind === "circle") return s.r; return s.s; };
const Rd_area2 = (s: Rd_Shape): number => { const k = s.kind; switch (k) { case "circle": return s.r; case "sq": return s.s; } };
const Rd_box = { n: 1, get twice(): number { return this.n * 2; }, set twice(v: number) { this.n = v / 2; } }; Rd_box.twice = 10;
const Rd_idOf = <T extends object>(p: T & { id: string }): string => p.id;
const Rd_both = <T extends object, U extends object>(p: T & U): [T, U] => [p, p];
sure([Rd_gp.x, Rd_gp.y, Rd_area({ kind: "sq", s: 4 }), Rd_area2({ kind: "circle", r: 5 }), Rd_box.n, Rd_box.twice, Rd_idOf({ id: "q", z: 1 }), Rd_both<{ a: number }, { b: string }>({ a: 1, b: "x" })[1].b].join(" ") === "9 12 4 5 5 10 q x", "namespaces in parts, a field under another name, setters, T & U");
function Re_o(a: string, ...b: string[]): string; function Re_o(a: number, ...b: number[]): number; function Re_o(a: string | number, ...b: (string | number)[]): string | number { return typeof a === "string" ? a : a + b.length; }
function Re_g(a: string): Generator<string>; function Re_g(a: number): Generator<number>; function* Re_g(a: string | number): Generator<string | number> { yield a; }
function Re_p(a: unknown, k: "s"): a is string; function Re_p(a: unknown, k: "n"): a is number; function Re_p(a: unknown, k: "s" | "n"): boolean { return k === "s" ? typeof a === "string" : typeof a === "number"; }
const Re_v: unknown = "qq"; const Re_str = (x: unknown): x is string => typeof x === "string";
const Re_h = (o: { k: string | number }): string => { if (Re_str(o.k)) return o.k; return "n"; };
type Re_N<T> = T extends `${infer B extends "a" | "b"}-${infer N extends number}` ? [B, N] : "no"; const Re_n: Re_N<"b-12"> = ["b", 12]; const Re_m: Re_N<"c-12"> = "no";
class Re_T { static readonly zero = new Re_T(0); #a = 1; private constructor(readonly c: number) {} static of(c: number): Re_T { return new Re_T(c); } has(o: object): boolean { return #a in o; } }
const Re_d = ({ a = 1, b: { c = "z" } = {} }: { a?: number; b?: { c?: string } } = {}): string => a + c;
const Re_t = [1, "a", true] as const; const Re_t0: (typeof Re_t)[0] = 1; const Re_b = (a: number, b = a + 1): number => a + b;
sure([Re_o("a", "b"), Re_o(1, 2, 3), [...Re_g("g")].join(), Re_p(Re_v, "s") ? Re_v.length : 0, Re_h({ k: "a" }), Re_n.length, Re_m, Re_T.of(2).c, Re_T.zero.has(Re_T.zero), Re_T.zero.has({}), Re_d(), Re_t0, Re_b(1)].join(" ") === "a 3 g 2 a 2 no 2 true false 1z 1 3", "overloads with rest, guards and generators, guards on fields, one object of a class, earlier parameters in defaults");
const Rf_o = { a: 1, b: "x" }; const Rf_r: { a: number } = Object.assign(Rf_o, { a: 2 }); const Rf_q: { a: number; b: string; c: boolean } = Object.assign({}, Rf_o, { c: true });
class Rf_P { x = 0; constructor(p: { x: number }) { Object.assign(this, { x: p.x }); } }
const Rf_i = new Map([["k", 1]])[Symbol.iterator](); const Rf_s = Rf_i.next(); const Rf_e = Rf_i.next();
const Rf_l = () => { type L = { a: number }; const l: L = { a: 1 }; return l; }; const Rf_k = () => { interface L { b: string } class K { constructor(readonly z: L) {} } return new K({ b: "k" }); };
sure([Rf_r.a, Rf_o.a, Rf_q.b, Rf_q.c, new Rf_P({ x: 3 }).x, Rf_s.done ? "" : Rf_s.value[0], Rf_e.done, "ab"[Symbol.iterator]().next().value, Rf_l().a, Rf_k().z.b].join(" ") === "2 2 x true 3 k true a 1 k", "Object.assign, iterators taken by hand, types that leave their function");
abstract class Rg_Ab { constructor(readonly tag: string) {} abstract id(): string; } class Rg_Im extends Rg_Ab { constructor(t: string) { super(t); } id(): string { return "im" + this.tag; } }
type Rg_AC = abstract new (t: string) => Rg_Ab; const Rg_ac: Rg_AC = Rg_Ab; const Rg_ad: Rg_AC = Rg_Im; const Rg_inst: InstanceType<typeof Rg_Ab> = new Rg_Im("x"); const Rg_reg: (new (t: string) => Rg_Ab)[] = [Rg_Im]; 
const Rg_args = (...a: [string] | [number, string]): string => a.length === 1 ? a[0] : a[1] + String(a[0]); 
type Rg_On = (...a: ["open", number] | ["close"]) => string; const Rg_on: Rg_On = (...a) => a[0]; 
function Rg_ev(...a: [kind: "n", v: number] | [kind: "s", v: string]): number { return a[0] === "n" ? a[1] + 1 : a[1].length; } 
class Rg_Em { emit(...a: ["x", number] | ["y"]): number { return a.length; } } 
sure([typeof Rg_ac, typeof Rg_ad, Rg_inst.id(), Rg_reg.map((C) => new C("r").id()).join(), Rg_args("a"), Rg_args(1, "b"), Rg_on("open", 1), Rg_on("close"), Rg_ev("n", 1), Rg_ev("s", "abc"), new Rg_Em().emit("x", 1), new Rg_Em().emit("y")].join(" ") === "function function imx imr a b1 open close 2 3 2 1", "abstract constructor types, a choice of argument lists, rest parameters of methods");
type Rh_R<T> = { ok: true; value: T } | { ok: false; errors: string[] }; interface Rh_T<T> { parse(v: unknown): Rh_R<T> }
const Rh_s = (test: (s: string) => string | null): Rh_T<string> => ({ parse: (v) => { if (typeof v !== "string") return { ok: false, errors: ["type"] }; const e = test(v); return e ? { ok: false, errors: [e] } : { ok: true, value: v }; } });
class Rh_Q { parts: string[] = []; id(s: string): string { return s; } go(q: { where?: string }): string { if (q.where) this.parts.push(`where ${this.id(q.where)}`); return this.parts.join(); } }
const Rh_l = [{ body: "x" }].at(-1), Rh_b = "x" as string; const Rh_e = [1, 2]; Rh_e.length = 0;
const Rh_u = new Uint8Array(4); Rh_u[0] = 300; const Rh_w = new Uint32Array([1, 2, 3]).map((x) => x * 2);
const Rh_m = (s: string): string[] => { const out: string[] = s.match(/[a-z]+/g) ?? []; let m: RegExpExecArray | null; const re = /(\d)/g; while ((m = re.exec(s))) out.push(m[0]); return out; };
const Rh_c = (n: number): number => { const even = (k: number): boolean => k === 0 || odd(k - 1); const odd = (k: number): boolean => k !== 0 && even(k - 1); return even(n) ? 1 : 0; };
const Rh_p: { a?: Record<string, number> } = { a: { k: 1 } }; const Rh_k = Object.entries(Rh_p.a ?? {}).map(([k, v]) => `${k}${[v, 1].reduce((a, b) => a + b, 0)}`);
sure([Rh_s(() => null).parse("a").ok, new Rh_Q().go({ where: "a" }), Rh_l?.body === Rh_b ? Rh_l.body : "", Rh_e.length, Rh_u[0], Rh_w.join("-"), Rh_m("ab 1").join("-"), Rh_c(4), Rh_k.join()].join(" ") === "true where a x 0 44 2-4-6 ab-1 1 k2", "callbacks with a body, typed arrays, matches, arrows that call later ones");
interface Ri_P { name: string; tags: string[]; at?: { x: number } | null }
const Ri_ps: Ri_P[] = [{ name: "a", tags: ["t"], at: { x: 2 } }, { name: "b", tags: [], at: null }], Ri_ns = [3, 4];
const Ri_miss = (go: () => unknown): string => { try { go(); return "went on"; } catch (e) { return e instanceof TypeError ? "threw" : "other"; } };
const Ri_sum = (ns: number[]): number => { let t = 0; for (let i = 0; i < ns.length; i++) t += ns[i] * 2; return t; };
const [Ri_first, , Ri_third] = Ri_ps; const { name: Ri_name } = Ri_ps[1]; Ri_ps[1].name += "!"; const Ri_fs = [(n: number) => n + 1];
sure([Ri_ps[0].name, Ri_ps[0].tags[0].length, Ri_ps[0].at!.x, Ri_first.name, Ri_name, Ri_ps[1].name, Ri_sum(Ri_ns), Ri_ns[0] < Ri_ns[1], "n" + Ri_ns[0], Ri_fs[0](1), Number.isNaN(Ri_ns[9] + 1), Ri_miss(() => Ri_ps[7].name), Ri_miss(() => Ri_ps[1].at!.x), Ri_miss(() => Ri_third.name), Ri_miss(() => Ri_fs[3](1)), Ri_miss(() => { const { name } = Ri_ps[8]; return name; })].join(" ")
  === "a 1 2 a b b! 14 true n3 2 true threw threw threw threw threw", "a read that may miss is used where a miss throws, and in arithmetic");
const Rj_a = (xs: number[]): number => { let i = 0; for (;;) { if (xs[i] === 3) return i; i++; if (i > 9) throw new Error("no"); } };
const Rj_b = (n: number): string => { while (true) { switch (n) { case 1: break; default: return "d"; } n = 2; } };
sure(Rj_a([1, 3]) === 1 && Rj_b(1) === "d", "a loop that only a return leaves");
const Rj_m = (s: string, re: RegExp): string => { let m: RegExpMatchArray | null; m = s.match(re); return m ? `${m[0]}${m.index ?? "none"}` : ""; };
sure(Rj_m("ab", /b/) === "b1" && Rj_m("ab", /b/g) === "bnone" && ("ab".match(/b/)?.index ?? 0) + 1 === 2, "a match with g has no index");
interface Rk_S { e?: string[]; n?: number | string; p?: string }
const Rk_a = (s: Rk_S, v: string): string => s.e && !s.e.includes(v) ? s.e.join() : s.p && new RegExp(s.p).test(v) ? s.p : "none";
const Rk_b = (x: string | number | boolean): string | number => typeof x === "string" || typeof x === "number" ? x : "other";
const Rk_c = (p: Record<string, number>, k: string): Record<string, number> => ({ ...p, [k]: 1 }), Rk_d = (o: Record<string, number>, k: string): boolean => delete o[k];
type Rk_J = null | number | Rk_J[] | { [k: string]: Rk_J }; const Rk_is = (v: Rk_J): v is Rk_J[] | { [k: string]: Rk_J } => typeof v === "object" && v !== null;
const Rk_e = (v: Rk_J): string => { if (!Rk_is(v)) return "leaf"; return Array.isArray(v) ? `list ${v.length}` : `record ${Object.keys(v).join()}`; };
const Rk_f = (go: (f: (...a: number[]) => void) => void): void => go((a: number | undefined) => { a?.toFixed(); });
type Rk_K = "a" | "b"; const Rk_list: readonly Rk_K[] = ["a", "b"], Rk_at = <T,>(xs: readonly T[], i: number): T => { const x = xs[i]; if (x === undefined) throw new RangeError("none"); return x; };
const Rk_js = (s: string): object => ({ [s]: 1 });
const Rk_g = (): { k: Rk_K } => { const k = Rk_at(Rk_list, 1); const o = { k }; return o; };
const Rk_h = new Map<string, number[]>(), Rk_i = (k: string): number => { let p = Rk_h.get(k); if (!p) Rk_h.set(k, (p = [])); p.push(1); return p.length; };
Rk_f((f) => f(1)); const Rk_o: { x?: string } = { x: undefined as string | undefined };
sure([Rk_a({ e: ["x"] }, "y"), Rk_a({ p: "a" }, "ab"), Rk_b(true), Object.keys(Rk_c({ a: 1 }, "b")).join(), Rk_d({ a: 1 }, "a"), Rk_e([1]), Rk_e({ a: 1 }), Rk_e(3), Rk_g().k, Rk_i("a") + Rk_i("a"), "a b".split(/\s+/).map((w) => w.length).join(), [[1], 2].flat().length, Object.keys(Rk_o).length, +"3", Object.fromEntries(["q"].map((k) => [k, 1])).q].join(" ")
  === "x a other a,b true list 1 record a leaf b 3 1,1 2 1 3 1", "narrowing through calls and choices, computed names, guards of a union, optional fields that hold undefined");
const Rl_get = <T, K extends keyof T>(t: T, k: K): T[K] => t[k], Rl_id = <T,>(x: T): T => x;
const Rl_a = <T, K extends keyof T>(t: T, k: K): boolean => { if (t[k]) return true; return Rl_get(t, k) !== undefined; }, Rl_b = <T,>(x: T | undefined): T | undefined => Rl_id(x);
sure(Rl_a({ n: 0 }, "n") && Rl_b<number>(undefined) === undefined, "a generic function that calls another whose parameters have the same names");
declare const Rm_tag: unique symbol; type Rm_Id = string & { readonly [Rm_tag]: "Id" }; type Rm_Eur = number & { readonly __brand: "eur" };
const Rm_isId = (s: string): s is Rm_Id => s.length > 3, Rm_a = (s: string): Rm_Id | null => Rm_isId(s) ? s : null, Rm_id = (s: string): Rm_Id => s as Rm_Id, Rm_eur = (n: number): Rm_Eur => n as Rm_Eur;
const Rm_len = (i: Rm_Id): number => i.length + i.toUpperCase().length, Rm_m = new Map<Rm_Id, number>(); Rm_m.set(Rm_id("a"), 1);
sure([Rm_a("abcd"), Rm_a("a"), Rm_len(Rm_id("ab")), Rm_m.get(Rm_id("a")), Rm_eur(1) + Rm_eur(2)].join() === "abcd,,4,1,3", "names for plain values that the program tells apart");
const Rm_log: string[] = [];
class Rm_R implements Disposable { [Symbol.dispose](): void { Rm_log.push("off"); } *[Symbol.iterator](): Generator<number> { yield 1; } ["size"](): number { return 2; } }
const Rm_use = (): number => { using r = new Rm_R(); using z = null; let n = r.size(); for (const x of r) n += x; return n; };
const Rm_free = { [Symbol.dispose]() { Rm_log.push("free"); }, a: 1 }, Rm_use2 = (): number => { using r = Rm_free; return r.a; };
sure(Rm_use() + Rm_use2() === 4 && Rm_log.join() === "off,free", "using, and members named by symbols");
const Rm_k = "kk"; interface Rm_K { [Rm_k]: number } const Rm_b: Rm_K = { kk: 1 }, Rm_c: Rm_K = { [Rm_k]: 2 };
type Rm_Deep<T> = T extends object ? { readonly [X in keyof T]: Rm_Deep<T[X]> } : T; const Rm_d: Rm_Deep<{ a: { b: number[] } }> = { a: { b: [1] } };
sure(Rm_b.kk + Rm_c.kk + Rm_d.a.b.length === 4, "names stated by a constant, and a type made from each part of another");
type Rm_Cat<A extends unknown[], B extends unknown[]> = [...A, ...B]; const Rm_e: Rm_Cat<[1, 2], [3]> = [1, 2, 3]; type Rm_Tail<T> = T extends [unknown, ...infer R] ? R : []; const Rm_f: Rm_Tail<[1, 2, 3]> = [2, 3];
const Rm_g = <T extends unknown[]>(...xs: T): [string, ...T] => ["a", ...xs], Rm_h: [string, number, boolean] = Rm_g(1, true);
const Rm_curry = <A, B extends unknown[], R>(f: (...a: [A, ...B]) => R, a: A): ((...b: B) => R) => (...b: B): R => f(a, ...b), Rm_all = <T extends unknown[]>(f: (a: string, ...b: T) => string, xs: [string, ...T]): string => f(...xs);
sure([...Rm_e, ...Rm_f, ...Rm_h, Rm_curry((a: number, b: number) => a + b, 1)(2), Rm_all((a: string, b: number) => a + b, ["z", 5])].join() === "1,2,3,2,3,a,1,true,3,z5", "tuples of any length in types");
type Rm_Ret<T> = T extends (...args: any[]) => infer R ? R : never; const Rm_i: Rm_Ret<(a: string, b: number) => boolean> = true; type Rm_First<T> = T extends (x: infer A, ...r: any[]) => any ? A : never; const Rm_j: Rm_First<(q: number) => void> = 3;
enum Rm_E { Up = "up", Down = "down" } enum Rm_N { A, B = 5 } const Rm_l = { a: 1, b: 2 }, Rm_n: number[] = Object.values(Rm_l), Rm_o: string[] = Object.values(Rm_E), Rm_p: (string | number)[] = Object.values(Rm_N);
const Rm_T = { x: () => 1, y: () => 2 } as const, Rm_q = (): number => { let n = 0; for (const [k, g] of Object.entries(Rm_T)) n += g() + k.length; return n; };
sure(Rm_i && Rm_j === 3 && [Rm_n, Rm_o, Rm_p, Rm_q()].join(";") === "1,2;up,down;A,B,0,5;5", "the values of an object whose fields are all known");
interface Rm_Node<T> { v: T; next: Rm_Node<T> | null } interface Rm_Num { v: number; next: Rm_Num | null } const Rm_r = (x: Rm_Num): Rm_Node<number> => x; type Rm_L<T> = null | [T, Rm_L<T>]; const Rm_s: Rm_L<number> = [1, [2, null]];
class Rm_C { m(): Rm_C { return this; } t(): this { return this; } } class Rm_D extends Rm_C { override m(): Rm_D { return this; } override t(): this { return this; } y = 2; }
sure(Rm_r({ v: 1, next: { v: 2, next: null } }).next?.v === 2 && Rm_s?.[0] === 1 && new Rm_D().m().t().y === 2, "types that hold themselves, and methods that give a narrower self");
const Rm_t = { f(): number { return this.a + this.b(); }, a: 1, b(): number { return 2; } }; interface Rm_H { f(): number; a: number } const Rm_u: Rm_H = { a: 4, f() { return this.a; } };
type Rm_Fn = { (x: number): string; tag: string }; const Rm_v: Rm_Fn = Object.assign((x: number) => String(x), { tag: "t" }), Rm_w: (x: number) => string = Rm_v, Rm_x = (x: Rm_Fn | number): number => typeof x === "function" ? 2 : x;
sure([Rm_t.f(), Rm_u.f(), Rm_v(1) + Rm_v.tag, Rm_w(2), Rm_x(Rm_v)].join() === "3,4,1t,2,2", "this in an object's methods, and functions with fields");
function* Rm_y(): Generator<number, string, boolean> { const b = yield 1; return b ? "a" : "b"; } function* Rm_z(): Generator<number, void> { const s: string = yield* Rm_y(); Rm_log.push(s); }
const Rm_a2 = Rm_y(); Rm_a2.next(); const Rm_b2 = Rm_a2.next(true); for (const x of Rm_z()) Rm_log.push(String(x));
class Rm_Range { constructor(private n: number) {} [Symbol.iterator](): Iterator<number> { let i = 0; const n = this.n; return { next(): IteratorResult<number, undefined> { return i < n ? { done: false, value: i++ } : { done: true, value: undefined }; } }; } }
sure((Rm_b2.done ? Rm_b2.value : "") === "a" && Rm_log.slice(2).join() === "1,b" && [...new Rm_Range(3)].join() === "0,1,2", "generators that return and take values, and iterators made by hand");
const Rm_c2 = new URL("/p?a=1", "https://x.y"), Rm_d2: ErrorOptions = { cause: 1 }, Rm_e2 = new Intl.NumberFormat("en-US").format(1234);
sure(Rm_c2.searchParams.get("a") === "1" && new Error("m", Rm_d2).cause === 1 && Rm_e2 === "1,234", "addresses, causes and numbers written for people");
type Rn_Rep<N extends number, A extends unknown[] = []> = A["length"] extends N ? A : Rn_Rep<N, [...A, 0]>; const Rn_a: Rn_Rep<3> = [0, 0, 0];
type Rn_Data<T> = { [K in keyof T as T[K] extends Function ? never : K]: T[K] }; const Rn_b: Rn_Data<{ a: 1; f(): void }> = { a: 1 };
const Rn_c = (x: string | null | undefined): number => x == null ? 0 : x.length, Rn_d = <T,>(x: T | null | undefined): x is T => x != null, Rn_e: number[] = [1, null, 2].filter(Rn_d);
const Rn_f = (x: unknown): string => x instanceof Date ? "d" + x.getTime() : x instanceof Map ? "m" + x.size : x instanceof Set ? "s" + x.size : x instanceof Uint8Array ? "u" + x.length : "none";
class Rn_g { static make(this: void): Rn_g { return new Rn_g(); } n = 1; } const Rn_h = (): Rn_g => Rn_g.make(), Rn_i = new AbortController(); Rn_i.abort("why");
const Rn_j = new Response("body", { status: 201, headers: { a: "b" } }), Rn_k = Buffer.from("hi");
sure([Rn_a.length, Rn_b.a, Rn_c(null), Rn_c("ab"), Rn_e, Rn_f(new Date(5)), Rn_f(new Map([[1, 2]])), Rn_f(new Set([1])), Rn_f(Rn_k), Rn_f(1), Rn_h().n, Rn_i.signal.aborted, Rn_j.status, Rn_j.headers.get("a"), Rn_k.toString("hex")].join()
  === "3,1,0,2,1,2,d5,m1,s1,u2,none,1,true,201,b,6869", "types that count, tests for no value, library classes, and the web's own objects");
type Ro_Res<T, E> = { ok: true; value: T } | { ok: false; error: E }; const Ro_ok = <T,>(value: T): Ro_Res<T, never> => ({ ok: true, value }), Ro_no = <E,>(error: E): Ro_Res<never, E> => ({ ok: false, error });
const Ro_a = (s: string): Ro_Res<number, string> => { const n = Number(s); return Number.isNaN(n) ? Ro_no("bad") : Ro_ok(n); }, Ro_b = (r: Ro_Res<number, string>): string => r.ok ? r.value.toFixed(1) : r.error.toUpperCase();
type Ro_Sch<T> = { parse(x: unknown): T }; type Ro_Inf<S> = S extends Ro_Sch<infer T> ? T : never; const Ro_c: Ro_Sch<string> = { parse: x => String(x) }, Ro_d: Ro_Inf<typeof Ro_c> = Ro_c.parse(7);
class Ro_Bus<E extends Record<string, readonly unknown[]>> { #n = new Map<keyof E, number>(); on<K extends keyof E>(k: K, f: (...a: E[K]) => string, ...a: E[K]): string { this.#n.set(k, 1); return f(...a) + this.#n.size; } }
const Ro_e = new Ro_Bus<{ a: [number]; b: [string, number] }>(), Ro_f = [Ro_e.on("a", n => n.toFixed(2), 1), Ro_e.on("b", (s, n) => s.toUpperCase() + n.toFixed(), "x", 2)];
enum Ro_Dir { Up, Down } const Ro_g: Record<Ro_Dir, string> = { [Ro_Dir.Up]: "u", [Ro_Dir.Down]: "d" }, Ro_h: "Down" = Ro_Dir[Ro_Dir.Down], Ro_i: Record<number, string> = { 1: "one" }; Ro_i[2] = "two";
class Ro_Ci { constructor(public r: number) {} area = (): number => this.r * this.twice(); twice = (): number => this.r * 2; }
const Ro_sig = <T,>(v: T): { get value(): T; set value(x: T) } => ({ get value() { return v; }, set value(x) { v = x; } }), Ro_j = Ro_sig(1); Ro_j.value += 4;
sure([Ro_b(Ro_a("5")), Ro_b(Ro_a("q")), Ro_d.length, Ro_f, Ro_g[Ro_Dir.Down], Ro_h, Ro_i[1], Ro_i[2], Ro_i[3] ?? "none", new Ro_Ci(3).area(), Ro_j.value, "a1b2".replace(/([a-z])(\d)/g, (_, a, b) => b + a.toUpperCase())].join()
  === "5.0,BAD,1,1.001,X22,d,Down,one,two,none,18,5,1A2B", "results, schemas, typed events, tables by enum, arrows as fields, accessors in types, and groups given to replace");
type Rp_A = { type: "inc"; by?: number } | { type: "add"; item: string }; type Rp_Of<T extends Rp_A["type"]> = Extract<Rp_A, { type: T }>; const Rp_a: Rp_Of<"add"> = { type: "add", item: "q" };
const Rp_b = (j: unknown): string => typeof j === "object" && j !== null && "id" in j && typeof j.id === "number" && "name" in j && typeof j.name === "string" ? j.name + j.id : "none";
class Rp_c { *[Symbol.iterator](): IterableIterator<number> { yield 1; yield 2; } } const Rp_d = <A extends readonly number[]>(k: string, ...a: A): A => a;
sure([Rp_a.item, Rp_b({ id: 1, name: "n" }), Rp_b({ id: 1 }), [...new Rp_c()].length, Rp_d("a", 3, 4)[1]].join() === "q,n1,none,2,4", "a choice named through a parameter, two names asked with in, and rest parameters of a chosen array");
class Rq_N<T> { next: Rq_N<T> | null = null; constructor(public v: T) {} } class Rq_L<T> { #h: Rq_N<T> | null = null; push(v: T): this { const n = new Rq_N(v); n.next = this.#h; this.#h = n; return this; } *[Symbol.iterator](): Generator<T> { for (let n = this.#h; n; n = n.next) yield n.v; } }
class Rq_P { constructor(readonly s: string) {} } type Rq_St = "idle" | "load" | "done"; const Rq_a = { idle: ["load"], load: ["done", "idle"], done: [] } as const satisfies Record<Rq_St, readonly Rq_St[]>, Rq_b: "load" = Rq_a.idle[0];
type Rq_O = { host: string; port: number; tls?: boolean }; const Rq_c = (o: Partial<Rq_O>): Rq_O => ({ host: o.host ?? "h", port: 1, ...(o.tls === undefined ? {} : { tls: o.tls }), ...(o.port && { port: o.port }) });
const Rq_d = new Array<number>(3).fill(7), Rq_e: ConstructorParameters<typeof Rq_P>[0] = "p";
sure([[...new Rq_L<number>().push(1).push(2)], Rq_b, JSON.stringify(Rq_c({ tls: true })), JSON.stringify(Rq_c({ port: 5 })), Rq_d, Rq_e].join() === '2,1,load,{"host":"h","port":1,"tls":true},{"host":"h","port":5},7,7,7,p', "a list walked by a for loop, tables that satisfy a type, parts of an object left out by a test, and a filled array");
class Rr_A { log: string[] = []; put(s: string): this { this.log.push(s); return this; } twice(s: string): this { return this.put(s).put(s); } } class Rr_B extends Rr_A { constructor(readonly name: string) { super(); } end(): string { return this.name + this.log.join(""); } }
interface Rr_I<T> { set(v: T): this; get(): T } class Rr_C<T> implements Rr_I<T> { constructor(private v: T) {} set(v: T): this { this.v = v; return this; } get(): T { return this.v; } extra(): number { return 9; } }
const Rr_kind = Symbol("kind"), Rr_shape = { [Rr_kind]: "circle" as const, r: 2 }, Rr_c: "circle" = Rr_shape[Rr_kind]; class Rr_D { [Rr_kind] = 5; } const Rr_o = (x: { [Rr_kind]?: number }): number => x[Rr_kind] ?? 0;
const Rr_now: () => number = Date.now, { max: Rr_max } = Math, Rr_lit = { k: "a" as const }, Rr_a: "a" = Rr_lit.k;
sure([new Rr_B("n").put("a").twice("b").end(), new Rr_C(1).set(2).extra(), Rr_c, new Rr_D()[Rr_kind], Rr_o({ [Rr_kind]: 3 }), Rr_o({}), [-1, 2].map(Math.abs), [1, 1.5].filter(Number.isInteger), Rr_now() > 0, Rr_max(1, 2), Rr_a].join() === "nabb,9,circle,5,3,0,1,2,1,true,2,a", "methods that give the object they are called on, fields named by a symbol, and library functions without their object");
const Rs_a1 = (a: number[], i: number): void => { if (i < a.length) a[i] = 1; };
const Rs_a2 = (a: number[]): void => { for (let i = 0; i < a.length; i++) a[i] = i; };
const Rs_a3 = (a: number[], i: number, j: number): void => { const x = a[i], y = a[j]; if (x === undefined || y === undefined) return; a[i] = y; a[j] = x; };
class Rs_Heap<T> { private a: T[] = []; constructor(private readonly less: (x: T, y: T) => boolean) {} push(v: T): void { this.a.push(v); let i = this.a.length - 1; while (i > 0) { const p = Math.floor((i - 1) / 2); const x = this.a[i], y = this.a[p]; if (x === undefined || y === undefined) break; this.a[i] = y; this.a[p] = x; i = p; } } pop(): T | undefined { const top = this.a[0]; const last = this.a.pop(); if (last !== undefined && this.a.length > 0) this.a[0] = last; return top; } }
const Rs_a5 = (a: number[], n: number): void => { a[n % a.length] = 1; a[0] = 2; a[a.length] = 3; a[a.length - 1] = 4; };
const Rs_a6 = (a: number[], i: number): void => { if (i >= a.length) return; a[i] = 1; const k = i - 1; a[k] = 2; a[i + 1] = 3; };
const Rs_a7 = (a: string[]): void => { let l = 0, r = a.length - 1; while (l < r) { const x = a[l], y = a[r]; if (x !== undefined && y !== undefined) { a[l] = y; a[r] = x; } l++; r--; } };
const Rs_a8 = (a: number[], i: number): void => { if (a[i] !== undefined) a[i] = 0; if (a[i]) a[i] = 5; };
const Rs_h = new Rs_Heap<number>((x, y) => x < y), Rs_v = [1, 2, 3], Rs_w = ["a", "b", "c"]; Rs_h.push(1); Rs_h.push(2); Rs_a3(Rs_v, 0, 2); Rs_a6(Rs_v, 2); Rs_a7(Rs_w); Rs_a2([1]); Rs_a1(Rs_v, 9); Rs_a5([1, 2], 5); Rs_a8(Rs_v, 0);
sure([Rs_h.pop(), Rs_v, Rs_w].join() === "2,0,2,1,3,c,b,a", "an item written below the length of its list");
type Rt_H = <T>(y: T) => T; interface Rt_Box<X> { map<U>(f: (x: X) => U): Rt_Box<U>; get(): X } const Rt_box = <X>(x: X): Rt_Box<X> => ({ map: f => Rt_box(f(x)), get: () => x });
const Rt_a = <T>(x: T): [Rt_H, T] => [y => y, x], Rt_b = <U>(b: Rt_Box<U>): Rt_Box<U[]> => b.map(x => [x]), Rt_c = <X>(x: X) => <U>(u: U): [X, U] => [x, u], Rt_d = <U>(v: U): [U, string] => Rt_c(v)("a"), Rt_e: Rt_H = <U>(y: U): U => y, Rt_f: Rt_H = Rt_e;
sure([Rt_a(1)[0]("s"), Rt_b(Rt_box(2)).map(x => x.length).get(), Rt_d(3), Rt_f(4)].join() === "s,1,3,a,4", "generic functions inside generic functions");
