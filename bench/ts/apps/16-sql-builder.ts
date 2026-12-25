// ORM layer: typed query builder with parameters | data/queries.json
"use sound";
import { readFileSync } from "node:fs";

type Op = "=" | "!=" | "<" | ">" | "in" | "like" | "is";
type Where = [column: string, op: Op, value: unknown] | { or?: Where[]; and?: Where[] };
interface Query { table: string; select?: string[]; join?: { table: string; on: [string, string] }[]; where?: Where; order?: [string, "asc" | "desc"][]; limit?: number }

class Builder {
  readonly params: unknown[] = [];
  private id(name: string): string { return name.split(".").map(p => (p === "*" ? p : `"${p}"`)).join("."); }
  private param(v: unknown): string { return `$${this.params.push(v)}`; }
  private where(w: Where): string {
    if (Array.isArray(w)) {
      const [c, op, v] = w;
      if (op === "in") return `${this.id(c)} in (${(v as readonly unknown[]).map(x => this.param(x)).join(", ")})`;
      return `${this.id(c)} ${op} ${v === null ? "null" : this.param(v)}`;
    }
    const [word, items] = w.or ? ["or", w.or] as const : ["and", w.and ?? []] as const;
    return `(${items.map(x => this.where(x)).join(` ${word} `)})`;
  }
  build(q: Query): string {
    const parts = [`select ${(q.select ?? ["*"]).map(c => this.id(c)).join(", ")}`, `from ${this.id(q.table)}`];
    for (const j of q.join ?? []) parts.push(`join ${this.id(j.table)} on ${this.id(j.on[0])} = ${this.id(j.on[1])}`);
    if (q.where) parts.push(`where ${this.where(q.where)}`);
    if (q.order) parts.push(`order by ${q.order.map(([c, d]) => `${this.id(c)} ${d}`).join(", ")}`);
    if (q.limit !== undefined) parts.push(`limit ${this.param(q.limit)}`);
    return parts.join(" ");
  }
}
function main(file: string): void {
  for (const q of JSON.parse(readFileSync(file, "utf8")) as Query[]) { const b = new Builder(); console.log(`${b.build(q)}\n  -- ${JSON.stringify(b.params)}`); }
}
if (process.argv[2] === "--help") console.log("usage: sql-builder FILE"); else main(process.argv[2]!);
