// codegen: TypeScript types from an OpenAPI document | data/openapi.json
"use sound";
import { readFileSync } from "node:fs";

interface Schema { $ref?: string; type?: string; enum?: string[]; items?: Schema; properties?: Record<string, Schema>; required?: string[]; nullable?: boolean; oneOf?: Schema[]; additionalProperties?: Schema; description?: string }
interface Operation { operationId: string; parameters?: { name: string; in: string; required?: boolean; schema: Schema }[]; requestBody?: Schema; responses: Record<string, Schema | null> }
interface Api { schemas: Record<string, Schema>; paths: Record<string, Record<string, Operation>> }
function type(s: Schema, pad = ""): string {
  const base = s.$ref ? s.$ref.slice(s.$ref.lastIndexOf("/") + 1) : s.enum ? s.enum.map(e => JSON.stringify(e)).join(" | ") : s.oneOf ? s.oneOf.map(o => type(o, pad)).join(" | ")
    : s.type === "array" ? (/[ |]/.test(type(s.items!, pad)) ? `(${type(s.items!, pad)})[]` : `${type(s.items!, pad)}[]`) : s.type === "object" ? body(s, pad) : s.type === "integer" ? "number" : s.type ?? "unknown";
  return s.nullable ? `${base} | null` : base;
}
function body(s: Schema, pad: string): string {
  if (!s.properties) return `Record<string, ${s.additionalProperties ? type(s.additionalProperties, pad) : "unknown"}>`;
  const lines = Object.entries(s.properties).map(([k, p]) => `${p.description ? `${pad}  /** ${p.description} */\n` : ""}${pad}  ${/^[a-z_$][\w$]*$/i.test(k) ? k : JSON.stringify(k)}${s.required?.includes(k) ? "" : "?"}: ${type(p, `${pad}  `)};`);
  return `{\n${lines.join("\n")}\n${pad}}`;
}
function main(file: string): void {
  const api = JSON.parse(readFileSync(file, "utf8")) as Api;
  for (const [name, s] of Object.entries(api.schemas)) console.log(s.type === "object" && s.properties ? `export interface ${name} ${body(s, "")}` : `export type ${name} = ${type(s)};`);
  console.log("export interface Client {");
  for (const [path, ops] of Object.entries(api.paths)) for (const [method, op] of Object.entries(ops)) {
    const args = (op.parameters ?? []).map(p => `${p.name}${p.required ? "" : "?"}: ${type(p.schema)}`); if (op.requestBody) args.unshift(`body: ${type(op.requestBody)}`);
    const ok = Object.entries(op.responses).find(([c]) => c.startsWith("2"))?.[1];
    console.log(`  /** ${method.toUpperCase()} ${path} */\n  ${op.operationId}(${args.join(", ")}): Promise<${ok ? type(ok, "  ") : "void"}>;`);
  }
  console.log("}");
}
if (process.argv[2] === "--help") console.log("usage: type-codegen FILE"); else main(process.argv[2]!);
