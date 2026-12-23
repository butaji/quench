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
console.log("holds");
