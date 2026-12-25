// comment form: keeps a safe subset of HTML | data/comments.json
"use sound";
import { readFileSync } from "node:fs";

const ALLOWED: ReadonlyMap<string, readonly string[]> = new Map([["a", ["href", "title"]], ["b", []], ["i", []], ["em", []], ["strong", []], ["p", []], ["br", []], ["code", []], ["ul", []], ["li", []]]);
const DROP = new Set(["script", "style", "iframe"]);
const text = (s: string): string => s.replace(/</g, "&lt;").replace(/>/g, "&gt;");
function sanitize(html: string): string {
  let out = "", skip: string | null = null; const open: string[] = [];
  for (let i = 0; i < html.length;) {
    const lt = html.indexOf("<", i), end = lt < 0 ? html.length : lt;
    if (!skip) out += text(html.slice(i, end));
    if (lt < 0) break;
    const gt = html.indexOf(">", lt); if (gt < 0) { if (!skip) out += text(html.slice(lt)); break; }
    i = gt + 1;
    const m = /^(\/?)([a-zA-Z][a-zA-Z0-9]*)([\s\S]*)$/.exec(html.slice(lt + 1, gt)); if (!m) continue;
    const name = m[2]!.toLowerCase(), attrs = ALLOWED.get(name);
    if (skip) { if (m[1]! && name === skip) skip = null; continue; }
    if (DROP.has(name)) { if (!m[1]!) skip = name; continue; }
    if (!attrs) continue;
    if (m[1]!) { const at = open.lastIndexOf(name); if (at >= 0) while (open.length > at) out += `</${open.pop()}>`; continue; }
    let kept = "";
    for (const a of m[3]!.matchAll(/([\w-]+)\s*=\s*"([^"]*)"/g)) { const k = a[1]!.toLowerCase(), v = a[2]!; if (attrs.includes(k) && !/^\s*javascript:/i.test(v)) kept += ` ${k}="${v}"`; }
    out += `<${name}${kept}>`; if (name !== "br") open.push(name);
  }
  while (open.length) out += `</${open.pop()}>`;
  return out;
}
if (process.argv[2] === "--help") console.log("usage: sanitize-html FILE"); else for (const c of JSON.parse(readFileSync(process.argv[2]!, "utf8")) as string[]) console.log(sanitize(c));
