// API gateway: token-bucket decisions over a request trace | data/trace.csv
"use sound";
import { readFileSync } from "node:fs";

interface Bucket { tokens: number; at: number }
class Limiter {
  readonly #buckets = new Map<string, Bucket>();
  constructor(private readonly rate: number, private readonly burst: number) {}
  take(key: string, now: number): { ok: boolean; retry: number } {
    const b = this.#buckets.get(key) ?? { tokens: this.burst, at: now };
    b.tokens = Math.min(this.burst, b.tokens + ((now - b.at) / 1000) * this.rate); b.at = now;
    this.#buckets.set(key, b);
    if (b.tokens < 1) return { ok: false, retry: Math.ceil(((1 - b.tokens) / this.rate) * 1000) };
    b.tokens -= 1; return { ok: true, retry: 0 };
  }
}
function main(file: string): void {
  const limiter = new Limiter(5, 10), denied = new Map<string, { n: number; retry: number }>();
  let total = 0;
  for (const line of readFileSync(file, "utf8").trim().split("\n")) {
    const cut = line.indexOf(","), ms = line.slice(0, cut), key = line.slice(cut + 1), r = limiter.take(key, Number(ms)); total++;
    if (!r.ok) { const d = denied.get(key) ?? { n: 0, retry: 0 }; d.n++; d.retry = Math.max(d.retry, r.retry); denied.set(key, d); }
  }
  console.log(`${total} requests`);
  for (const [k, d] of [...denied].sort((a, b) => b[1].n - a[1].n || (a[0] < b[0] ? -1 : 1))) console.log(`${k}: ${d.n} x 429, longest Retry-After ${d.retry} ms`);
}
if (process.argv[2] === "--help") console.log("usage: rate-limit FILE"); else main(process.argv[2]!);
