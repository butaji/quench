// CMS import: unique slugs for titles | data/titles.txt
"use sound";
import { readFileSync } from "node:fs";

const MAP: Readonly<Record<string, string>> = { "ß": "ss", "ø": "o", "æ": "ae", "ł": "l", "đ": "d", "&": " and ", "@": " at ", "%": " percent " };
class Slugs {
  private readonly used = new Map<string, number>();
  static base(title: string, max = 48): string {
    const s = title.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[ßøæłđ&@%]/g, c => (MAP[c]!)).replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
    return s.length <= max ? s : s.slice(0, s.lastIndexOf("-", max));
  }
  next(title: string): string { const s = Slugs.base(title) || "untitled", n = this.used.get(s) ?? 0; this.used.set(s, n + 1); return n ? `${s}-${n + 1}` : s; }
}
function main(file: string): void { const slugs = new Slugs(); for (const t of readFileSync(file, "utf8").trim().split("\n")) console.log(slugs.next(t)); }
if (process.argv[2] === "--help") console.log("usage: slugify FILE"); else main(process.argv[2]!);
