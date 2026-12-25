// LLM client: rebuilds messages from a server-sent event stream | data/stream.txt
"use sound";
import { readFileSync } from "node:fs";

interface Sse { event: string; data: string }
interface Delta { index?: number; name?: string; text?: string }
type Block = { type: "text"; text: string } | { type: "tool"; name: string; json: string };
class SseParser {
  private buffer = ""; private event = "message"; private data: string[] = [];
  *push(chunk: string): Generator<Sse> {
    this.buffer += chunk; let nl: number;
    while ((nl = this.buffer.indexOf("\n")) >= 0) {
      const line = this.buffer.slice(0, nl); this.buffer = this.buffer.slice(nl + 1);
      if (line === "") { if (this.data.length) yield { event: this.event, data: this.data.join("\n") }; this.event = "message"; this.data = []; }
      else if (line.startsWith("event: ")) this.event = line.slice(7); else if (line.startsWith("data: ")) this.data.push(line.slice(6));
    }
  }
}
function main(file: string): void {
  const text = readFileSync(file, "utf8"), parser = new SseParser(), blocks: Block[] = []; let events = 0;
  for (let i = 0; i < text.length; i += 64) for (const e of parser.push(text.slice(i, i + 64))) {
    events++; const d = JSON.parse(e.data) as Delta;
    const i = d.index ?? 0;
    if (e.event === "start") blocks[i]! = d.name ? { type: "tool", name: d.name, json: "" } : { type: "text", text: "" };
    else if (e.event === "delta") { const b = blocks[i]!, t = d.text ?? ""; if (b.type === "text") b.text += t; else b.json += t; }
  }
  console.log(`${events} events`); for (const b of blocks) console.log(b.type === "text" ? b.text : `${b.name}(${Object.entries(JSON.parse(b.json) as Record<string, unknown>).map(([k, v]) => `${k}=${JSON.stringify(v)}`).join(", ")})`);
}
if (process.argv[2] === "--help") console.log("usage: sse-stream FILE"); else main(process.argv[2]!);
