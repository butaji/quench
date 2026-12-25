// scheduler: the next runs of cron expressions | data/crontab.txt
"use sound";
import { readFileSync } from "node:fs";

type Field = Set<number>;
const LIMITS = [[0, 59], [0, 23], [1, 31], [1, 12], [0, 6]] as const;
function field(text: string, [low, high]: readonly [number, number]): Field {
  const out: Field = new Set();
  for (const part of text.split(",")) {
    const [span = "", step = "1"] = part.split("/");
    const [a = low, b = high] = span === "*" ? [low, high] : span.includes("-") ? span.split("-").map(Number) : [Number(span), part.includes("/") ? high : Number(span)];
    for (let v = a; v <= b; v += Number(step)) out.add(v);
  }
  return out;
}
function next(fields: Field[], from: number): Date {
  const min = fields[0]!, hour = fields[1]!, dom = fields[2]!, mon = fields[3]!, dow = fields[4]!, t = new Date(from);
  t.setUTCSeconds(0, 0); t.setUTCMinutes(t.getUTCMinutes() + 1);
  for (;;) {
    if (!mon.has(t.getUTCMonth() + 1)) { t.setUTCMonth(t.getUTCMonth() + 1, 1); t.setUTCHours(0, 0); }
    else if (!dom.has(t.getUTCDate()) || !dow.has(t.getUTCDay())) { t.setUTCDate(t.getUTCDate() + 1); t.setUTCHours(0, 0); }
    else if (!hour.has(t.getUTCHours())) t.setUTCHours(t.getUTCHours() + 1, 0);
    else if (!min.has(t.getUTCMinutes())) t.setUTCMinutes(t.getUTCMinutes() + 1);
    else return t;
  }
}
function main(file: string): void {
  const start = Date.UTC(2026, 1, 27, 22, 58);
  for (const line of readFileSync(file, "utf8").trim().split("\n")) {
    const ws = line.split(/\s+/), fields = ws.slice(0, 5).map((w, i) => field(w, LIMITS[i]!)), runs: string[] = [];
    for (let t = start; runs.length < 3;) { const d = next(fields, t); runs.push(d.toISOString().slice(0, 16)); t = d.getTime(); }
    console.log(`${ws.slice(5).join(" ")}: ${runs.join(", ")}`);
  }
}
if (process.argv[2] === "--help") console.log("usage: cron-next FILE"); else main(process.argv[2]!);
