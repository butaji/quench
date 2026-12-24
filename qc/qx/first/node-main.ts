// The first run of the Node image: what a small program uses lies together in the image (qc/kernel/heap.qc). Its text is dropped.
import { readFileSync } from "node:fs";
interface Row { id: number; name: string }
const file: string = process.argv[2] ?? import.meta.filename;
const own: Row[] = readFileSync(file, "utf8").split("\n").map((name, id): Row => ({ id, name }));
console.log(own.length, "%s", { own: own[0], list: [1, "two"] }, [1.5, null], new Map([["k", 1]]));
console.error("a warning");
class Shape { constructor(name) { this.name = name } get label() { return `<${this.name}>` } area() { return 0 } static of(n) { return new Shape(n) } }
class Square extends Shape { #side: number; constructor(side) { super("square"); this.#side = side } area() { return this.#side ** 2 } }
const rows = [3, 1, 2].map((side) => new Square(side)).sort((a, b) => a.area() - b.area());
const byName = new Map(), seen = new Set(["a", "b"]);
for (const [i, r] of rows.entries()) byName.set(i, (byName.get(i) ?? 0) + r.area());
const { a = 1, ...rest } = { b: 2, c: [1, , 3], ["d" + 1]: null };
const text = "id,name,price\n1,Tea,2.50\n2,Coffee,3.75";
const table = text.split("\n").slice(1).map((l) => l.split(",")).filter((r) => r.length === 3 && /^\d+$/.test(r[0]));
const total = table.reduce((sum, [, , price]) => sum + Number(price), 0);
let out = `${"total".padEnd(8)}|${total.toFixed(2).padStart(8, " ")}|${Shape.of("x").label}`;
out += JSON.stringify(JSON.parse('{"k":[1,2.5,"s",true,null],"o":{"p":"q"}}'), null, 2) + text.replace(/(\w+),/g, (m, w) => w.toUpperCase() + ";").trim();
function* count(n) { let i = 0; while (i < n) yield i++ }
try { null.x } catch (e) { out += e instanceof TypeError ? e.name : e.message } finally { out += [...count(3)].join("-") }
switch (Object.keys(rest).length) { case 0: break; default: out += Object.entries(rest).flat().includes(2) + String(seen.has("a")) + a }
out += [Math.max(1, 2), Math.round(2.5), Math.floor(-0.5), parseInt("42px", 10), 0xff.toString(16), "abc".charCodeAt(1), "a-b".indexOf("-"), Date.UTC(2020, 0, 1), new Date(0).toISOString(), "ab".localeCompare("b")].join();
process.stdout.write(out);
