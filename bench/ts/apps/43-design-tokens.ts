// design system build: tokens to CSS variables with contrast checks | data/tokens-design.json
"use sound";
import { readFileSync } from "node:fs";

type Rgb = [number, number, number];
type Tokens = { [k: string]: string | Tokens };
const rgb = (hex: string): Rgb => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16)) as Rgb;
const luminance = (c: Rgb): number => { const [r, g, b] = c.map(v => { const s = v / 255; return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4; }); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
const contrast = (a: string, b: string): number => { const [x, y] = [luminance(rgb(a)), luminance(rgb(b))].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
const mix = (a: string, b: string, t: number): string => { const x = rgb(a), y = rgb(b); return "#" + x.map((v, i) => Math.round(v + (y[i] - v) * t).toString(16).padStart(2, "0")).join(""); };
function* flat(t: Tokens, path: string[] = []): Generator<[string, string]> { for (const [k, v] of Object.entries(t)) if (typeof v === "string") yield [[...path, k].join("-"), v]; else yield* flat(v, [...path, k]); }
function main(file: string): void {
  const { tokens, pairs } = JSON.parse(readFileSync(file, "utf8")) as { tokens: Tokens; pairs: [string, string][] };
  const all = new Map(flat(tokens)), resolve = (v: string): string => { const m = /^\{(.+)\}$/.exec(v); return m ? resolve(all.get(m[1]!.replace(/\./g, "-"))!) : v; };
  console.log(":root {");
  for (const [k, v] of all) { const c = resolve(v); console.log(`  --${k}: ${c};`); if (k.endsWith("-base")) { console.log(`  --${k}-hover: ${mix(c, "#000000", 0.12)};`); console.log(`  --${k}-soft: ${mix(c, "#ffffff", 0.85)};`); } }
  console.log("}");
  for (const [f, b] of pairs) { const r = contrast(resolve(all.get(f)!), resolve(all.get(b)!)); console.log(`/* ${f} on ${b}: ${r.toFixed(2)} ${r >= 7 ? "AAA" : r >= 4.5 ? "AA" : "FAIL"} */`); }
}
if (process.argv[2] === "--help") console.log("usage: design-tokens FILE"); else main(process.argv[2]!);
