// firewall sync: addresses against CIDR ranges | data/network.json
"use sound";
import { readFileSync } from "node:fs";

interface Range { net: number; mask: number; label: string }
const toInt = (ip: string): number => ip.split(".").reduce((n, o) => { const v = Number(o); if (!(v >= 0 && v <= 255)) throw new RangeError(`bad address ${ip}`); return n * 256 + v; }, 0);
function range([cidr, label]: [string, string]): Range {
  const [ip, bits] = cidr.split("/"), mask = bits === "0" ? 0 : (0xffffffff << (32 - Number(bits))) >>> 0;
  return { net: (toInt(ip!) & mask) >>> 0, mask, label };
}
function main(file: string): void {
  const { allow, addresses } = JSON.parse(readFileSync(file, "utf8")) as { allow: [string, string][]; addresses: string[] };
  const ranges = allow.map(range).sort((a, b) => b.mask - a.mask);
  for (const a of addresses) {
    try { const n = toInt(a), hit = ranges.find(r => ((n & r.mask) >>> 0) === r.net); console.log(`${a}: ${hit ? `allow (${hit.label})` : "deny"}`); }
    catch (e) { console.log(`${a}: ${(e as RangeError).message}`); }
  }
}
if (process.argv[2] === "--help") console.log("usage: ip-allowlist FILE"); else main(process.argv[2]!);
