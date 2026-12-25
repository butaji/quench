// docs build: one Markdown page to HTML | data/page.md
"use sound";
import { readFileSync } from "node:fs";

const escape = (s: string): string => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const inline = (s: string): string => escape(s)
  .replace(/`([^`]+)`/g, "<code>$1</code>")
  .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
  .replace(/\*([^*]+)\*/g, "<em>$1</em>")
  .replace(/\[([^\]]+)\]\(([^)]+)\)/g, '<a href="$2">$1</a>');

function render(md: string): string {
  const out: string[] = [], lines = md.split("\n");
  let para: string[] = [], list: "ul" | "ol" | null = null;
  const flush = (): void => { if (para.length) { out.push(`<p>${inline(para.join(" "))}</p>`); para = []; } if (list) { out.push(`</${list}>`); list = null; } };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!;
    let m: RegExpMatchArray | null;
    if (line.startsWith("```")) {
      flush(); const code: string[] = [];
      while (!lines[++i].startsWith("```")) code.push(lines[i]!);
      out.push(`<pre><code class="language-${line.slice(3)}">${escape(code.join("\n"))}</code></pre>`);
    } else if ((m = line.match(/^(#{1,6}) (.*)$/))) { flush(); const n = m[1]!.length; out.push(`<h${n} id="${m[2]!.toLowerCase().replace(/[^\w]+/g, "-")}">${inline(m[2]!)}</h${n}>`); }
    else if ((m = line.match(/^(?:([-*])|\d+\.) (.*)$/))) {
      const kind = m[1] ? "ul" : "ol";
      if (list !== kind) { flush(); out.push(`<${kind}>`); list = kind; }
      out.push(`<li>${inline(m[2]!)}</li>`);
    } else if (line.startsWith("> ")) { flush(); out.push(`<blockquote>${inline(line.slice(2))}</blockquote>`); }
    else if (line.trim() === "") flush(); else { if (list) flush(); para.push(line); }
  }
  flush();
  return out.join("\n");
}
if (process.argv[2] === "--help") console.log("usage: markdown FILE"); else console.log(render(readFileSync(process.argv[2]!, "utf8")));
