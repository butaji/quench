// form backend: a schema library in miniature, with inferred types | data/signups.json
"use sound";
import { readFileSync } from "node:fs";

type Result<T> = { readonly ok: true; readonly value: T } | { readonly ok: false; readonly errors: string[] };
interface Type<T> { parse(v: unknown, at: string): Result<T> }
const fail = (e: string): { ok: false; errors: string[] } => ({ ok: false, errors: [e] });
const string = (test: (s: string) => string | null = () => null): Type<string> => ({ parse: (v, at) => { if (typeof v !== "string") return fail(`${at}: not text`); const e = test(v.trim()); return e ? fail(`${at}: ${e}`) : { ok: true, value: v.trim() }; } });
const int = (low: number, high: number): Type<number> => ({ parse: (v, at) => (Number.isInteger(Number(v)) && Number(v) >= low && Number(v) <= high ? { ok: true, value: Number(v) } : fail(`${at}: not between ${low} and ${high}`)) });
const optional = <T,>(t: Type<T>): Type<T | undefined> => ({ parse: (v, at) => (v === undefined || v === "" ? { ok: true, value: undefined } : t.parse(v, at)) });
interface Signup { email: string; password: string; age?: number; country: string }
const email = string(s => (/^[^\s@]+@[^\s@]+\.[a-z]{2,}$/i.test(s) ? null : "not an address"));
const password = string(s => (s.length < 10 ? "too short" : !/\d/.test(s) || !/[a-z]/i.test(s) ? "needs letters and digits" : null));
const age = optional(int(13, 120)), country = string(s => (/^[A-Z]{2}$/.test(s) ? null : "not a country code"));
const form: Type<Signup> = {
  parse: (v, at) => {
    if (typeof v !== "object" || v === null) return fail(`${at}: not an object`);
    const row: Readonly<Record<string, unknown>> = v, errors: string[] = [];
    const field = <T,>(k: string, t: Type<T>): T | undefined => { const r = t.parse(row[k], k); if (r.ok) return r.value; errors.push(...r.errors); return undefined; };
    const value = { email: field("email", email) ?? "", password: field("password", password) ?? "", age: field("age", age), country: field("country", country) ?? "" };
    return errors.length ? { ok: false, errors } : { ok: true, value };
  },
};
const welcome = (s: Signup): string => `welcome ${s.email} from ${s.country}${s.age === undefined ? "" : `, ${s.age}`}`;
function main(file: string): void { for (const row of JSON.parse(readFileSync(file, "utf8")) as unknown[]) { const r = form.parse(row, "form"); console.log(r.ok ? welcome(r.value) : r.errors.join("; ")); } }
if (process.argv[2] === "--help") console.log("usage: signup-check FILE"); else main(process.argv[2]!);
