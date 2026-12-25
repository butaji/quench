// static site: builds a search index and answers a query | data/docs.json
"use sound";
import { readFileSync } from "node:fs";

interface Doc { title: string; body: string }
type Posting = Map<number, number>;
const STOP = new Set(["the", "a", "an", "and", "or", "of", "to", "in", "is", "for", "with", "on", "it", "as", "by"]);
const words = (s: string): string[] => (s.toLowerCase().match(/[a-z0-9]+/g) ?? []).filter(w => !STOP.has(w)).map(w => (w.length > 3 && w.endsWith("s") ? w.slice(0, -1) : w));
class Index {
  private readonly post = new Map<string, Posting>(); private readonly len: number[] = [];
  constructor(private readonly docs: Doc[]) { docs.forEach((d, i) => { const ws = [...words(d.title), ...words(d.title), ...words(d.body)]; this.len.push(ws.length); for (const w of ws) { let p = this.post.get(w); if (!p) this.post.set(w, (p = new Map())); p.set(i, (p.get(i) ?? 0) + 1); } }); }
  search(q: string): [string, number][] {
    const score = new Map<number, number>(), avg = this.len.reduce((a, b) => a + b, 0) / this.len.length;
    for (const w of new Set(words(q))) { const p = this.post.get(w); if (!p) continue; const idf = Math.log(1 + (this.docs.length - p.size + 0.5) / (p.size + 0.5)); for (const [d, tf] of p) score.set(d, (score.get(d) ?? 0) + (idf * tf * 2.2) / (tf + 1.2 * (0.25 + (0.75 * this.len[d]!) / avg))); }
    return [...score].sort((a, b) => b[1] - a[1] || a[0] - b[0]).slice(0, 3).map(([d, s]) => [this.docs[d]!.title, s]);
  }
}
function main(file: string): void { const { docs, queries } = JSON.parse(readFileSync(file, "utf8")) as { docs: Doc[]; queries: string[] }; const ix = new Index(docs); for (const q of queries) console.log(`${q}: ${ix.search(q).map(([t, s]) => `${t} (${s.toFixed(3)})`).join(", ") || "nothing"}`); }
if (process.argv[2] === "--help") console.log("usage: doc-search FILE"); else main(process.argv[2]!);
