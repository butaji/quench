// auth middleware: decodes tokens and checks the claims | data/tokens.json
"use sound";
import { readFileSync } from "node:fs";

interface Claims { iss?: string; sub?: string; aud?: string | string[]; exp?: number; nbf?: number; scope?: string }
const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const CODE = new Map([...ALPHABET].map((c, i) => [c, i] as const));
function decode(s: string): string {
  let bits = 0, n = 0, hex = "";
  for (const c of s) {
    const v = CODE.get(c); if (v === undefined) throw new Error("not base64url");
    bits = (bits << 6) | v; n += 6;
    if (n >= 8) { n -= 8; hex += "%" + ((bits >> n) & 255).toString(16).padStart(2, "0"); bits &= (1 << n) - 1; }
  }
  return decodeURIComponent(hex);
}
interface Want { iss: string; aud: string; scope: string; now: number }
function check(token: string, want: Want): string {
  const parts = token.split(".");
  if (parts.length !== 3) return "malformed";
  try {
    const head = JSON.parse(decode(parts[0]!)) as { alg?: unknown }, c = JSON.parse(decode(parts[1]!)) as Claims;
    if (head.alg === "none") return "unsigned";
    if (c.iss !== want.iss) return `wrong issuer ${c.iss}`;
    if (![c.aud].flat().includes(want.aud)) return "wrong audience";
    if ((c.exp ?? 0) <= want.now) return "expired";
    if ((c.nbf ?? 0) > want.now) return "not yet valid";
    return c.scope?.split(" ").includes(want.scope) ? `ok ${c.sub}` : `missing scope ${want.scope}`;
  } catch (e: unknown) { return `malformed: ${e instanceof SyntaxError ? "json" : (e as Error).message}`; }
}
function main(file: string): void {
  const { want, tokens } = JSON.parse(readFileSync(file, "utf8")) as { want: Want; tokens: string[] };
  tokens.forEach((t, i) => console.log(`${i}: ${check(t, want)}`));
}
if (process.argv[2] === "--help") console.log("usage: jwt-inspect FILE"); else main(process.argv[2]!);
