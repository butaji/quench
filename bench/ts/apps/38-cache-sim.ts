// capacity planning: hit rates of an LRU cache with TTL over a trace | data/cache-trace.txt
"use sound";
import { readFileSync } from "node:fs";

class Lru<K, V> {
  private readonly map = new Map<K, { value: V; expires: number }>(); hits = 0; misses = 0; evicted = 0;
  constructor(private readonly max: number, private readonly ttl: number) {}
  get(k: K, now: number, load: (k: K) => V): V {
    const e = this.map.get(k);
    if (e && e.expires > now) { this.hits++; this.map.delete(k); this.map.set(k, e); return e.value; }
    this.misses++; const value = load(k); this.map.delete(k); this.map.set(k, { value, expires: now + this.ttl });
    if (this.map.size > this.max) { this.map.delete(this.map.keys().next().value!); this.evicted++; }
    return value;
  }
}
function main(file: string): void {
  const trace = readFileSync(file, "utf8").trim().split("\n");
  for (const size of [8, 32, 128]) { const c = new Lru<string, number>(size, 400); trace.forEach((k, t) => c.get(k, t, s => s.length)); console.log(`size ${size}: hit rate ${((100 * c.hits) / trace.length).toFixed(1)}%, ${c.evicted} evicted`); }
}
if (process.argv[2] === "--help") console.log("usage: cache-sim FILE"); else main(process.argv[2]!);
