// form backend: a schema library in miniature, with inferred types | data/signups.json
import { readFileSync } from "node:fs";

type Result<T> = { ok: true; value: T } | { ok: false; errors: string[] };
interface Type<T> { parse(v: unknown, at: string): Result<T> }
type Infer<S> = S extends Type<infer T> ? T : never;
const fail = (e: string): { ok: false; errors: string[] } => ({ ok: false, errors: [e] });
const string = (test: (s: string) => string | null = () => null): Type<string> => ({ parse: (v, at) => { if (typeof v !== "string") return fail(`${at}: not text`); const e = test(v.trim()); return e ? fail(`${at}: ${e}`) : { ok: true, value: v.trim() }; } });
const int = (low: number, high: number): Type<number> => ({ parse: (v, at) => (Number.isInteger(Number(v)) && +(v as string) >= low && +(v as string) <= high ? { ok: true, value: Number(v) } : fail(`${at}: not between ${low} and ${high}`)) });
const optional = <T,>(t: Type<T>): Type<T | undefined> => ({ parse: (v, at) => (v === undefined || v === "" ? { ok: true, value: undefined } : t.parse(v, at)) });
function object<S extends Record<string, Type<any>>>(shape: S): Type<{ [K in keyof S]: Infer<S[K]> }> {
  return { parse(v, at) {
    if (typeof v !== "object" || v === null) return fail(`${at}: not an object`);
    const value: any = {}, errors: string[] = [];
    for (const k in shape) { const r = shape[k].parse((v as any)[k], k); if (r.ok) value[k] = r.value; else errors.push(...r.errors); }
    return errors.length ? { ok: false, errors } : { ok: true, value };
  } };
}
const Signup = object({
  email: string(s => (/^[^\s@]+@[^\s@]+\.[a-z]{2,}$/i.test(s) ? null : "not an address")),
  password: string(s => (s.length < 10 ? "too short" : !/\d/.test(s) || !/[a-z]/i.test(s) ? "needs letters and digits" : null)),
  age: optional(int(13, 120)), country: string(s => (/^[A-Z]{2}$/.test(s) ? null : "not a country code")),
});
type Signup = Infer<typeof Signup>;
const welcome = (s: Signup): string => `welcome ${s.email} from ${s.country}${s.age === undefined ? "" : `, ${s.age}`}`;
function main(file: string): void { for (const row of JSON.parse(readFileSync(file, "utf8")) as unknown[]) { const r = Signup.parse(row, "form"); console.log(r.ok ? welcome(r.value) : r.errors.join("; ")); } }
if (process.argv[2] === "--help") console.log("usage: signup-check FILE"); else main(process.argv[2]);
