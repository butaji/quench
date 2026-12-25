// review bot: a unified diff of two versions of a file | data/old.txt data/new.txt
"use sound";
import { readFileSync } from "node:fs";

type Op = { tag: " " | "-" | "+"; text: string; a: number; b: number };
function diff(a: string[], b: string[]): Op[] {
  const n = a.length, m = b.length, lcs = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) lcs[i]![j] = a[i] === b[j] ? lcs[i + 1]![j + 1]! + 1 : Math.max(lcs[i + 1]![j]!, lcs[i]![j + 1]!);
  const ops: Op[] = []; let i = 0, j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && a[i] === b[j]) ops.push({ tag: " ", text: a[i]!, a: ++i, b: ++j });
    else if (i < n && (j === m || lcs[i + 1]![j]! >= lcs[i]![j + 1]!)) ops.push({ tag: "-", text: a[i]!, a: ++i, b: j });
    else ops.push({ tag: "+", text: b[j]!, a: i, b: ++j });
  }
  return ops;
}
function* hunks(ops: Op[], context = 2): Generator<Op[]> {
  let start = -1, end = -1;
  for (let k = 0; k < ops.length; k++) {
    if (ops[k]!.tag === " ") continue;
    if (start >= 0 && k - context > end) { yield ops.slice(start, end); start = -1; }
    if (start < 0) start = Math.max(0, k - context);
    end = Math.min(ops.length, k + context + 1);
  }
  if (start >= 0) yield ops.slice(start, end);
}
function main(one: string, two: string): void {
  const read = (f: string): string[] => readFileSync(f, "utf8").trimEnd().split("\n");
  console.log(`--- old\n+++ new`);
  for (const h of hunks(diff(read(one), read(two)))) {
    const count = (t: string): number => h.filter(o => o.tag !== t).length;
    console.log(`@@ -${h[0]!.a},${count("+")} +${h[0]!.b},${count("-")} @@`);
    for (const o of h) console.log(o.tag + o.text);
  }
}
if (process.argv[2] === "--help") console.log("usage: diff OLD NEW"); else main(process.argv[2]!, process.argv[3]!);
