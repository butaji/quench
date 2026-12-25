// i18n build: formats ICU messages with plurals and selects | data/messages.json
"use sound";
import { readFileSync } from "node:fs";

type Args = Record<string, string | number>;
const own = <T,>(of: Record<string, T>, name: string): T | undefined => Object.hasOwn(of, name) ? (of[name]!) : undefined;
const PLURAL: Record<string, (n: number) => string> = {
  en: n => (n === 1 ? "one" : "other"),
  pl: n => (n === 1 ? "one" : n % 10 >= 2 && n % 10 <= 4 && !(n % 100 >= 12 && n % 100 <= 14) ? "few" : "many"),
  es: n => (n === 1 ? "one" : "other"),
};
function close(s: string, from: number): number {
  for (let i = from, depth = 0; i < s.length; i++) { if (s[i] === "{") depth++; else if (s[i] === "}" && --depth === 0) return i; }
  throw new Error(`unbalanced: ${s}`);
}
function format(msg: string, args: Args, lang: string, count?: number): string {
  let out = "";
  for (let i = 0; i < msg.length; i++) {
    if (msg[i] === "#" && count !== undefined) { out += count; continue; }
    if (msg[i] !== "{") { out += msg[i]; continue; }
    const end = close(msg, i), body = msg.slice(i + 1, end); i = end;
    const m = /^\s*(\w+)\s*,\s*(plural|select)\s*,/.exec(body);
    if (!m) { out += own(args, body.trim()) ?? `{${body}}`; continue; }
    const value = String(own(args, m[1]!)), cases = new Map<string, string>();
    for (let k = m[0]!.length; k < body.length;) {
      const open = body.indexOf("{", k); if (open < 0) break;
      const shut = close(body, open); cases.set(body.slice(k, open).trim(), body.slice(open + 1, shut)); k = shut + 1;
    }
    const n = m[2]! === "plural" ? Number(value) : undefined;
    const pick = n === undefined ? cases.get(value) : cases.get(`=${n}`) ?? cases.get((PLURAL[lang]!)(n));
    out += format(pick ?? cases.get("other")!, args, lang, n ?? count);
  }
  return out;
}
function main(file: string): void {
  const { messages, calls } = JSON.parse(readFileSync(file, "utf8")) as { messages: Record<string, Record<string, string>>; calls: [string, Args][] };
  for (const [key, args] of calls) for (const [lang, texts] of Object.entries(messages)) console.log(`${lang}: ${format((texts[key]!), args, lang)}`);
}
if (process.argv[2] === "--help") console.log("usage: i18n FILE"); else main(process.argv[2]!);
