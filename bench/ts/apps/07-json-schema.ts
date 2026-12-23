// API gateway: validates a request body against a JSON Schema | data/signup.json
import { readFileSync } from "node:fs";

interface Schema {
  type?: "object" | "array" | "string" | "number" | "integer" | "boolean";
  required?: string[]; properties?: Record<string, Schema>; additionalProperties?: boolean;
  items?: Schema; minItems?: number; enum?: unknown[]; pattern?: string; minLength?: number; maxLength?: number; minimum?: number; maximum?: number;
}
const typeOf = (v: unknown): string => v === null ? "null" : Array.isArray(v) ? "array" : typeof v;

function validate(s: Schema, v: any, path: string, errors: string[]): string[] {
  const t = typeOf(v);
  if (s.type && s.type !== t && !(s.type === "integer" && Number.isInteger(v))) { errors.push(`${path}: expected ${s.type}, got ${t}`); return errors; }
  if (s.enum && !s.enum.includes(v)) errors.push(`${path}: not one of ${s.enum.join(", ")}`);
  if (t === "string") {
    if (s.minLength !== undefined && v.length < s.minLength) errors.push(`${path}: shorter than ${s.minLength}`);
    if (s.maxLength !== undefined && v.length > s.maxLength) errors.push(`${path}: longer than ${s.maxLength}`);
    if (s.pattern && !new RegExp(s.pattern).test(v)) errors.push(`${path}: does not match ${s.pattern}`);
  } else if (t === "number") {
    if (s.minimum !== undefined && v < s.minimum) errors.push(`${path}: less than ${s.minimum}`);
    if (s.maximum !== undefined && v > s.maximum) errors.push(`${path}: more than ${s.maximum}`);
  } else if (t === "array") {
    if (s.minItems !== undefined && v.length < s.minItems) errors.push(`${path}: fewer than ${s.minItems} items`);
    if (s.items) v.forEach((x: unknown, i: number) => validate(s.items!, x, `${path}[${i}]`, errors));
  } else if (t === "object") {
    for (const k of s.required ?? []) if (!(k in v)) errors.push(`${path}.${k}: missing`);
    for (const k of Object.keys(v)) {
      const own = s.properties?.[k];
      if (own) validate(own, v[k], `${path}.${k}`, errors);
      else if (s.additionalProperties === false) errors.push(`${path}.${k}: unknown`);
    }
  }
  return errors;
}
function main(file: string): void {
  const { schema, bodies } = JSON.parse(readFileSync(file, "utf8")) as { schema: Schema; bodies: unknown[] };
  bodies.forEach((b, i) => { const e = validate(schema, b, "$", []); console.log(`body ${i}: ${e.length ? 422 : 200}${e.map(x => `\n  ${x}`).join("")}`); });
}
if (process.argv[2] === "--help") console.log("usage: json-schema FILE"); else main(process.argv[2]);
