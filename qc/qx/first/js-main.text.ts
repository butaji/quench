// Text: a tokenizer, a small template language, numbers and dates as text.
import { readFileSync } from "node:fs";
type Token = { kind: "word" | "number" | "string" | "mark"; text: string; line: number };
enum Level { Low = 1, High }
class ParseError extends Error { constructor(message: string, readonly line: number) { super(message); this.name = "ParseError"; } }
function* tokens(src: string): Generator<Token> {
  const re = /\s+|([A-Za-z_]\w*)|(\d+(?:\.\d+)?)|"((?:[^"\\]|\\.)*)"|([^\s\w])/gy; let line = 1, m: RegExpExecArray | null;
  while (re.lastIndex < src.length && (m = re.exec(src))) {
    if (m[1] !== undefined) yield { kind: "word", text: m[1], line }; else if (m[2] !== undefined) yield { kind: "number", text: m[2], line };
    else if (m[3] !== undefined) yield { kind: "string", text: m[3].replace(/\\(.)/g, "$1"), line }; else if (m[4]) yield { kind: "mark", text: m[4], line };
    line += m[0].split("\n").length - 1;
  }
}
const own = readFileSync(new URL(import.meta.url), "utf8").slice(0, 900), counts: Record<string, number> = {};
for (const t of tokens(own)) counts[t.kind] = (counts[t.kind] ?? 0) + 1;
const escape = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const fill = (t: string, vars: Record<string, unknown>) => t.replace(/\{\{\s*([\w.]+)\s*(?:\|\s*(\w+))?\s*\}\}/g, (_, key: string, how?: string) => {
  const v = key.split(".").reduce<any>((o, k) => o?.[k], vars); return how === "upper" ? String(v).toUpperCase() : escape(`${v ?? ""}`);
});
const out: string[] = [fill("{{ user.name | upper }} <{{user.mail}}> {{none}}", { user: { name: "ann", mail: "a&b@c.d" } })];
for (const [k, n] of Object.entries(counts).sort(([a], [b]) => a.localeCompare(b))) out.push(`${k.padEnd(10, ".")}${String(n).padStart(5)}`);
const when = new Date(Date.UTC(2024, 1, 29, 12, 30)); out.push(when.toISOString().slice(0, 16).replace("T", " "), String(when.getUTCDay()), Level[Level.High]);
out.push((1234567.891).toFixed(2).replace(/\B(?=(\d{3})+(?!\d))/g, ","), (255).toString(2), Number("0x1f").toString(), parseFloat("3.5kg").toString(), (0.1 + 0.2).toPrecision(3));
try { if (!/^\p{Lu}/u.test("élan")) throw new ParseError("no capital", 3); } catch (e) { if (e instanceof ParseError) out.push(`${e.name}: ${e.message} at ${e.line}`); else throw e; }
out.push("a-b_c d".split(/[-_ ]/).map((w, i) => i ? w[0].toUpperCase() + w.slice(1) : w).join(""), "x".repeat(3), "  trim ".trim(), "a,b;c".split(/[,;]/).reverse().join("|"), [..."héllo"].length + "", "abc".at(-1)!, encodeURIComponent("a b/ü"), decodeURIComponent("%C3%BC"));
for (let i = 0, s = "key = value # note"; i < s.length; i++) if (s[i] === "#" || s.charCodeAt(i) === 61) out.push(s.substring(0, i).trimEnd(), String(s.indexOf("v", i)), String(s.lastIndexOf(" ")), String(s.startsWith("key")), String(s.endsWith("note")), String(s.includes("=")));
for (const m of "k1=v1&k2=v2".matchAll(/(?<key>\w+)=(?<value>\w+)/g)) out.push(`${m.groups!.key}:${m.groups!.value}`);
console.log(out.join("\n"));
