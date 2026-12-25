// pre-push hook: looks for credentials in staged text | data/staged.txt
"use sound";
import { readFileSync } from "node:fs";

interface Detector { name: string; hint: string; test: RegExp }
const DETECTORS: readonly Detector[] = [
  { name: "aws-access-key", hint: "AKIA", test: /\bAKIA[0-9A-Z]{16}\b/ },
  { name: "github-token", hint: "ghp_", test: /\bghp_[A-Za-z0-9]{36}\b/ },
  { name: "slack-webhook", hint: "hooks.slack.com", test: /hooks\.slack\.com\/services\/T\w+\/B\w+\/\w+/ },
  { name: "private-key", hint: "-----BEGIN", test: /-----BEGIN (?:RSA |EC )?PRIVATE KEY-----/ },
  { name: "password-in-url", hint: "://", test: /[a-z]+:\/\/[^\/\s:]+:[^\/\s@]+@/ },
];
function entropy(s: string): number {
  const counts = new Map<string, number>();
  for (const c of s) counts.set(c, (counts.get(c) ?? 0) + 1);
  let bits = 0;
  for (const n of counts.values()) bits -= (n / s.length) * Math.log2(n / s.length);
  return bits;
}
function main(file: string): void {
  let hits = 0;
  readFileSync(file, "utf8").split("\n").forEach((line, i) => {
    const d = DETECTORS.find(d => line.includes(d.hint) && d.test.test(line));
    const assigned = d ? null : /(?:secret|token|key)["']?\s*[:=]\s*["']([\w+\/=-]{20,})["']/i.exec(line);
    const name = d?.name ?? (assigned && entropy(assigned[1]!) > 3.8 ? "high-entropy" : null);
    if (name) { hits++; console.log(`${i + 1}: ${name}`); }
  });
  console.log(hits ? `blocked: ${hits} possible secrets` : "clean");
}
if (process.argv[2] === "--help") console.log("usage: secret-scan FILE"); else main(process.argv[2]!);
