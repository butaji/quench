// payments: Luhn, IBAN and card brands for a batch | data/payments.txt
"use sound";
import { readFileSync } from "node:fs";

type Kind = { kind: "card"; brand: string } | { kind: "iban"; country: string } | { kind: "invalid"; why: string };
const BRANDS: [RegExp, string][] = [[/^4\d{12}(?:\d{3})?$/, "visa"], [/^5[1-5]\d{14}$/, "mastercard"], [/^3[47]\d{13}$/, "amex"], [/^6011\d{12}$/, "discover"]];
const IBAN: ReadonlyMap<string, number> = new Map([["DE", 22], ["ES", 24], ["FR", 27], ["GB", 22], ["PL", 28], ["NL", 18]]);
function luhn(s: string): boolean { let sum = 0; for (let i = 0; i < s.length; i++) { let d = s.charCodeAt(s.length - 1 - i) - 48; if (i % 2 && (d *= 2) > 9) d -= 9; sum += d; } return sum % 10 === 0; }
function mod97(s: string): number { let r = 0; for (const c of s.slice(4) + s.slice(0, 4)) { const v = parseInt(c, 36); r = (r * (v > 9 ? 100 : 10) + v) % 97; } return r; }
function classify(raw: string): Kind {
  const s = raw.replace(/[\s-]/g, "");
  if (/^\d+$/.test(s)) { const brand = BRANDS.find(([re]) => re.test(s))?.[1]; return !brand ? { kind: "invalid", why: "unknown brand" } : luhn(s) ? { kind: "card", brand } : { kind: "invalid", why: "check digit" }; }
  const country = s.slice(0, 2), length = IBAN.get(country);
  if (length === undefined) return { kind: "invalid", why: "unknown country" };
  if (s.length !== length) return { kind: "invalid", why: "length" };
  return mod97(s) === 1 ? { kind: "iban", country } : { kind: "invalid", why: "checksum" };
}
const mask = (s: string): string => s.replace(/[\s-]/g, "").replace(/^(.{4}).*(.{4})$/, "$1****$2");
function main(file: string): void { for (const line of readFileSync(file, "utf8").trim().split("\n")) { const k = classify(line); console.log(`${mask(line)} ${k.kind} ${k.kind === "card" ? k.brand : k.kind === "iban" ? k.country : k.why}`); } }
if (process.argv[2] === "--help") console.log("usage: payment-check FILE"); else main(process.argv[2]!);
