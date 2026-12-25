// deploy check: parses .env files, expands variables and compares with the required list | data/app.env
"use sound";
import { readFileSync } from "node:fs";

type Kind = "string" | "number" | "url" | "boolean";
const REQUIRED: readonly (readonly [string, Kind])[] = [["PORT", "number"], ["DATABASE_URL", "url"], ["REDIS_URL", "url"], ["LOG_LEVEL", "string"], ["DEBUG", "boolean"], ["STRIPE_KEY", "string"], ["PUBLIC_URL", "url"], ["WORKERS", "number"]];

function parse(text: string): Map<string, string> {
  const env = new Map<string, string>();
  for (const line of text.split("\n")) {
    const m = /^\s*(?:export\s+)?([A-Z_][A-Z0-9_]*)\s*=\s*(.*?)\s*$/.exec(line);
    if (!m) continue;
    let value = m[2]!;
    if (value.startsWith("'")) { env.set(m[1]!, value.slice(1, -1)); continue; }
    value = value.startsWith('"') ? value.slice(1, value.lastIndexOf('"')).replace(/\\n/g, "\n") : value.replace(/\s+#.*$/, "");
    env.set(m[1]!, value.replace(/\$\{(\w+)\}/g, (_, name) => env.get(String(name)) ?? ""));
  }
  return env;
}
const CHECKS: { [K in Kind]: (v: string) => boolean } = {
  string: v => v.length > 0, number: v => v !== "" && !isNaN(Number(v)),
  url: v => /^[a-z]+:\/\/[^\s]+$/.test(v), boolean: v => v === "true" || v === "false",
};
function main(file: string): void {
  const env = parse(readFileSync(file, "utf8"));
  let bad = 0;
  for (const [name, kind] of REQUIRED) {
    const v = env.get(name), state = v === undefined ? "missing" : CHECKS[kind](v) ? "ok" : `not a ${kind}`;
    if (state !== "ok") bad++;
    console.log(`${name}: ${state}`);
  }
  console.log(`${env.size} variables, ${bad} problems, PUBLIC_URL=${env.get("PUBLIC_URL")}`);
}
if (process.argv[2] === "--help") console.log("usage: dotenv-check FILE"); else main(process.argv[2]!);
