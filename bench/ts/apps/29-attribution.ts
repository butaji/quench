// marketing ETL: landing URLs to channels | data/landings.txt
"use sound";
import { readFileSync } from "node:fs";

type Channel = "paid" | "email" | "social" | "organic" | "referral" | "direct";
function query(url: string): Map<string, string> {
  const at = url.indexOf("?"), out = new Map<string, string>();
  if (at >= 0) for (const kv of url.slice(at + 1).split("#")[0]!.split("&")) { const [k, v = ""] = kv.split("="); out.set(k!, decodeURIComponent(v.replace(/\+/g, " "))); }
  return out;
}
const host = (url: string): string => url.split("/")[2]?.replace(/^www\./, "") ?? "";
const SOCIAL = new Set(["facebook.com", "instagram.com", "t.co", "linkedin.com"]), SEARCH = ["google.", "bing.", "duckduckgo."];
function channel(q: Map<string, string>, ref: string): Channel {
  const medium = q.get("utm_medium")?.toLowerCase() ?? "";
  if (q.has("gclid") || q.has("fbclid") || /^(cpc|ppc|paid)/.test(medium)) return "paid";
  if (medium === "email") return "email";
  if (medium === "social" || SOCIAL.has(ref)) return "social";
  if (SEARCH.some(s => ref.startsWith(s))) return "organic";
  return ref ? "referral" : "direct";
}
function main(file: string): void {
  const n = new Map<Channel, number>(), campaigns = new Map<string, number>();
  for (const line of readFileSync(file, "utf8").trim().split("\n")) {
    const [url, ref = ""] = line.split("\t"), q = query(url!), c = channel(q, host(ref)); n.set(c, (n.get(c) ?? 0) + 1);
    const name = q.get("utm_campaign"); if (name) campaigns.set(name, (campaigns.get(name) ?? 0) + 1);
  }
  for (const [c, k] of [...n].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1))) console.log(`${c}: ${k}`);
  console.log([...campaigns].sort((a, b) => b[1] - a[1]).map(([c, k]) => `${c} (${k})`).join(", "));
}
if (process.argv[2] === "--help") console.log("usage: attribution FILE"); else main(process.argv[2]!);
