// webhook endpoint: HMAC-SHA256 signatures checked without dependencies | data/webhooks.json
"use sound";
import { readFileSync } from "node:fs";

const K = new Uint32Array(64), H0 = new Uint32Array(8);
for (let n = 2, i = 0; i < 64; n++) {
  let prime = true; for (let d = 2; d * d <= n; d++) if (n % d === 0) { prime = false; break; }
  if (!prime) continue;
  if (i < 8) H0[i] = (Math.sqrt(n) % 1) * 2 ** 32;
  K[i++] = (Math.cbrt(n) % 1) * 2 ** 32;
}
const rotr = (x: number, n: number): number => (x >>> n) | (x << (32 - n));
function sha256(msg: number[]): number[] {
  const len = msg.length, bytes = [...msg, 0x80];
  while (bytes.length % 64 !== 56) bytes.push(0);
  for (let i = 7; i >= 0; i--) bytes.push(Math.floor((len * 8) / 2 ** (8 * i)) & 255);
  const h = Array.from(H0), w = new Uint32Array(64);
  for (let off = 0; off < bytes.length; off += 64) {
    for (let i = 0; i < 16; i++) w[i] = (bytes[off + 4 * i]! << 24) | (bytes[off + 4 * i + 1]! << 16) | (bytes[off + 4 * i + 2]! << 8) | bytes[off + 4 * i + 3]!;
    for (let i = 16; i < 64; i++) {
      const a = w[i - 15]!, b = w[i - 2]!;
      w[i] = w[i - 16]! + (rotr(a, 7) ^ rotr(a, 18) ^ (a >>> 3)) + w[i - 7]! + (rotr(b, 17) ^ rotr(b, 19) ^ (b >>> 10));
    }
    let a = h[0]!, b = h[1]!, c = h[2]!, d = h[3]!, e = h[4]!, f = h[5]!, g = h[6]!, x = h[7]!;
    for (let i = 0; i < 64; i++) {
      const t1 = (x + (rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25)) + ((e & f) ^ (~e & g)) + K[i]! + w[i]!) | 0;
      const t2 = ((rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) | 0;
      x = g; g = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + t2) | 0;
    }
    [a, b, c, d, e, f, g, x].forEach((v, i) => { h[i]! = (h[i]! + v) | 0; });
  }
  return h.flatMap(v => [v >>> 24, (v >>> 16) & 255, (v >>> 8) & 255, v & 255]);
}
const ascii = (s: string): number[] => Array.from(s, c => c.charCodeAt(0));
function hmac(key: string, text: string): string {
  let k = ascii(key); if (k.length > 64) k = sha256(k);
  const block = Array.from({ length: 64 }, (_, i) => k[i] ?? 0);
  return sha256([...block.map(b => b ^ 0x5c), ...sha256([...block.map(b => b ^ 0x36), ...ascii(text)])]).map(b => b.toString(16).padStart(2, "0")).join("");
}
function same(a: string, b: string): boolean { let d = a.length ^ b.length; for (let i = 0; i < a.length; i++) d |= a.charCodeAt(i) ^ b.charCodeAt(i); return d === 0; }
interface Hook { id: string; timestamp: number; body: string; signature: string }
function main(file: string): void {
  const { secret, now, hooks } = JSON.parse(readFileSync(file, "utf8")) as { secret: string; now: number; hooks: Hook[] };
  for (const h of hooks) console.log(`${h.id}: ${now - h.timestamp > 300 ? "expired" : same(hmac(secret, `${h.timestamp}.${h.body}`), h.signature) ? "ok" : "bad signature"}`);
}
if (process.argv[2] === "--help") console.log("usage: webhook-verify FILE"); else main(process.argv[2]!);
