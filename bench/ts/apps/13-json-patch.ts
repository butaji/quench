// config service: applies RFC 6902 patches to a document | data/patch.json
import { readFileSync } from "node:fs";

type Json = null | boolean | number | string | Json[] | { [k: string]: Json };
type Patch = { op: "add" | "replace" | "test"; path: string; value: Json } | { op: "remove"; path: string } | { op: "move" | "copy"; from: string; path: string };
const tokens = (p: string): string[] => p.split("/").slice(1).map(t => t.replace(/~1/g, "/").replace(/~0/g, "~"));
const get = (doc: Json, path: string): Json => tokens(path).reduce((v: any, k) => { if (v === null || !(k in v)) throw new Error(`no value at ${path}`); return v[k]; }, doc);
const same = (a: Json, b: Json): boolean => JSON.stringify(a) === JSON.stringify(b);

function change(doc: Json, path: string, act: (parent: any, key: string) => void): void {
  const ts = tokens(path), key = ts.pop()!;
  act(ts.reduce((v: any, k) => v[k], doc), key);
}
const add = (doc: Json, path: string, value: Json): void => change(doc, path, (p, k) => { if (Array.isArray(p)) p.splice(k === "-" ? p.length : +k, 0, value); else p[k] = value; });
const remove = (doc: Json, path: string): void => { get(doc, path); change(doc, path, (p, k) => { if (Array.isArray(p)) p.splice(+k, 1); else delete p[k]; }); };

function apply(doc: Json, p: Patch): void {
  switch (p.op) {
    case "add": return add(doc, p.path, p.value);
    case "remove": return remove(doc, p.path);
    case "replace": remove(doc, p.path); return add(doc, p.path, p.value);
    case "copy": return add(doc, p.path, JSON.parse(JSON.stringify(get(doc, p.from))));
    case "move": { const v = get(doc, p.from); remove(doc, p.from); return add(doc, p.path, v); }
    case "test": if (!same(get(doc, p.path), p.value)) throw new Error(`test failed at ${p.path}`);
  }
}
function main(file: string): void {
  const { doc, patches } = JSON.parse(readFileSync(file, "utf8")) as { doc: Json; patches: Patch[][] };
  patches.forEach((ps, i) => {
    const copy: Json = JSON.parse(JSON.stringify(doc));
    try { ps.forEach(p => apply(copy, p)); console.log(`patch ${i}: ${JSON.stringify(copy)}`); }
    catch (e) { console.log(`patch ${i}: rejected, ${(e as Error).message}`); }
  });
}
if (process.argv[2] === "--help") console.log("usage: json-patch FILE"); else main(process.argv[2]);
