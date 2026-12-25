// textfile collector: aggregates samples into the Prometheus format | data/samples.txt
"use sound";
import { readFileSync } from "node:fs";

type Labels = Record<string, string>;
const key = (l: Labels): string => Object.keys(l).sort().map(k => `${k}="${(l[k]!)}"`).join(",");
abstract class Metric {
  constructor(readonly name: string, readonly help: string) {}
  abstract readonly type: string; protected abstract lines(): Iterable<string>;
  render(): string { return [`# HELP ${this.name} ${this.help}`, `# TYPE ${this.name} ${this.type}`, ...this.lines()].join("\n"); }
}
class Counter extends Metric {
  readonly type = "counter"; private readonly values = new Map<string, number>();
  inc(l: Labels, by = 1): void { const k = key(l); this.values.set(k, (this.values.get(k) ?? 0) + by); }
  protected *lines(): Generator<string> { for (const [k, v] of this.values) yield `${this.name}{${k}} ${v}`; }
}
class Histogram extends Metric {
  readonly type = "histogram"; private readonly rows = new Map<string, { counts: number[]; sum: number; n: number }>();
  constructor(name: string, help: string, private readonly buckets: number[]) { super(name, help); }
  observe(l: Labels, v: number): void { const k = key(l), r = this.rows.get(k) ?? { counts: this.buckets.map(() => 0), sum: 0, n: 0 }; this.rows.set(k, r); this.buckets.forEach((b, i) => { if (v <= b) r.counts[i]!++; }); r.sum += v; r.n++; }
  protected *lines(): Generator<string> { for (const [k, r] of this.rows) { for (const [i, b] of this.buckets.entries()) yield `${this.name}_bucket{${k},le="${b}"} ${r.counts[i]}`; yield `${this.name}_bucket{${k},le="+Inf"} ${r.n}`; yield `${this.name}_sum{${k}} ${r.sum}`; yield `${this.name}_count{${k}} ${r.n}`; } }
}
function main(file: string): void {
  const total = new Counter("http_requests_total", "Requests served."), took = new Histogram("http_request_ms", "Request time.", [10, 50, 100, 500]);
  for (const line of readFileSync(file, "utf8").trim().split("\n")) { const [method = "", route = "", status = "", ms = ""] = line.split(" "); total.inc({ route, method, status }); took.observe({ route }, Number(ms)); }
  console.log(total.render()); console.log(took.render());
}
if (process.argv[2] === "--help") console.log("usage: metrics FILE"); else main(process.argv[2]!);
