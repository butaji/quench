// asset step: minifies a style sheet | data/site.css
"use sound";
import { readFileSync } from "node:fs";

interface Rule { selector: string; decls: Map<string, string> }
const tidy = (v: string): string => v.trim().replace(/\s+/g, " ").replace(/\b0(?:px|em|rem|%)\b/g, "0").replace(/\b0\.(\d)/g, ".$1").replace(/#([0-9a-f])\1([0-9a-f])\2([0-9a-f])\3\b/gi, "#$1$2$3").replace(/\s*,\s*/g, ",");
function parse(css: string): (Rule | string)[] {
  const out: (Rule | string)[] = []; let i = 0;
  while (i < css.length) {
    const open = css.indexOf("{", i); if (open < 0) break;
    const selector = css.slice(i, open).trim(); let depth = 1, end = open + 1;
    for (; depth; end++) { if (css[end] === "{") depth++; else if (css[end] === "}") depth--; }
    const body = css.slice(open + 1, end - 1); i = end;
    if (selector.startsWith("@")) { out.push(body.includes("{") ? `${tidy(selector)}{${print(parse(body))}}` : `${selector}{${tidy(body)}}`); continue; }
    const decls = new Map<string, string>();
    for (const d of body.split(";")) { const c = d.indexOf(":"); if (c > 0) decls.set(d.slice(0, c).trim(), tidy(d.slice(c + 1))); }
    if (decls.size) out.push({ selector: selector.split(",").map(s => s.trim().replace(/\s*([>+~])\s*/g, "$1").replace(/\s+/g, " ")).join(","), decls });
  }
  return out;
}
function print(rules: (Rule | string)[]): string {
  const seen: { selector: string; body: string }[] = []; let out = "";
  const flush = (): void => { for (const r of seen) out += `${r.selector}{${r.body}}`; seen.length = 0; };
  for (const r of rules) {
    if (typeof r === "string") { flush(); out += r; continue; }
    const body = [...r.decls].map(([k, v]) => `${k}:${v}`).join(";"), last = seen.at(-1);
    if (last?.body === body) last.selector += `,${r.selector}`; else seen.push({ selector: r.selector, body });
  }
  flush(); return out;
}
function main(file: string): void { const css = readFileSync(file, "utf8"), min = print(parse(css.replace(/\/\*[\s\S]*?\*\//g, ""))); console.log(min); console.log(`/* ${css.length} -> ${min.length} */`); }
if (process.argv[2] === "--help") console.log("usage: css-minify FILE"); else main(process.argv[2]!);
