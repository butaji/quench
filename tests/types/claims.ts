"use sound";
// A claim that types cannot prove is tested when it runs: the value is what the program says, or a TypeError tells.
type Level = "low" | "high" | 3 | null;
interface Named { name: string; note?: string }
interface Tree extends Named { size: number; kids: Tree[]; at: [number, Level]; by: Record<string, boolean>; readonly any: unknown }

const good = '{"name":"a","size":1,"kids":[{"name":"b","size":2,"kids":[],"at":[1,null],"by":{}}],"at":[2,"low"],"by":{"x":true},"any":[1]}';
const tried = (what: string, run: () => unknown): void => {
  try { console.log(what, JSON.stringify(run())); } catch (e) { console.log(what, e instanceof TypeError ? e.message : "no TypeError"); }
};
const tree = (text: string): string => (JSON.parse(text) as Tree).kids.map(k => k.name).join();
const first = (xs: readonly string[]): string => xs[0]!.toUpperCase();
const level = (x: unknown): Level => x as Level;

tried("tree", () => tree(good));
for (const [from, to] of [['"size":2', '"size":"2"'], ['"kids":[]', '"kids":{}'], ['[1,null]', '[1]'], ['[2,"low"]', '[2,"mid"]'], ["true", "1"], ['"name":"b",', ""], ['"name":"a"', '"name":"a","note":7']] as const) tried(to, () => tree(good.replace(from, to)));
tried("null", () => tree("null"));
tried("first", () => first(["one"]));
tried("no first", () => first([]));
tried("chain", () => { const x = [{ deep: { n: 1 } }, undefined]; return x.map(o => o?.deep!.n ?? "none"); });
for (const x of ["low", "mid", 3, 4, null, undefined]) tried("level " + String(x), () => level(x));
tried("string", () => (("a" + "b") as "ab").length);
class Bag { n = 2; times?: (by: number) => number = by => this.n * by; get(k: number): Bag | undefined { return k > 0 ? this : undefined; } add(by: number): number { return this.n + by; } }
const bag: { at?: Bag } = { at: new Bag() }, none: { at?: Bag } = {};
tried("keeps this", () => bag.at!.add!(3) + bag.at!.get(1)!.n);
tried("chain end", () => bag.at?.get(1)!);
tried("chain end missing", () => none.at?.get(1)!);
tried("then chained", () => none.at!?.add(1));
const RATES = { low: 1, "very high": 2 };
type Rate = keyof typeof RATES;
interface Taxed { rate: Rate; by: keyof Named }
for (const [rate, by] of [["low", "note"], ["mid", "name"], ["very high", "size"]] as const) tried("taxed " + rate, () => (JSON.parse(JSON.stringify({ rate, by })!) as Taxed).by);
tried("rate", () => RATES["low" + "" as Rate]);
tried("error", () => { try { throw new RangeError("far"); } catch (e) { return (e as RangeError).message; } });
tried("no error", () => { try { throw "far"; } catch (e) { return (e as Error).message; } });
const cells: number[] = [1, 2];
let turn = 0;
tried("item write", () => { cells[turn++]! += 5; cells[2]! = 9; return [...cells, turn]; });
tried("hole", () => { cells[7]! = 1; return cells; });
tried("before the start", () => { cells[-1]! = 1; return cells; });
const table: Record<string, number> = { a: 1 };
tried("named", () => { table["b"]! = 2; return ["a", "b"].map(k => (table[k]!)); });
tried("inherited name", () => { const k = "to" + "String"; return (table[k]!); });
tried("write to an inherited name", () => { const k = "to" + "String"; table[k]! = 1; return table; });
enum Mode { Off, On = 4 }
for (const n of [0, 4, 2]) tried("mode " + n, () => n as unknown as Mode);
tried("open record", () => (JSON.parse('{"a":[1]}') as Readonly<Record<string, unknown>>).a);
tried("not a record", () => JSON.parse("7") as Readonly<Record<string, unknown>>);
tried("fresh", () => [["a", 1], ["b", 2]].map(([k, n]) => [k, n] as [string, number]));
