// booking app: bookings to an iCalendar feed | data/bookings.json
"use sound";
import { readFileSync } from "node:fs";

interface Booking { id: string; title: string; start: string; minutes: number; where?: string; note?: string; repeat?: { every: "WEEKLY" | "DAILY"; count: number } }
const stamp = (d: Date): string => d.toISOString().replace(/[-:]|\.\d{3}/g, "");
const escape = (s: string): string => s.replace(/([\\;,])/g, "\\$1").replace(/\n/g, "\\n");
function fold(line: string): string { let out = ""; while (line.length > 75) { out += line.slice(0, 75) + "\r\n "; line = line.slice(75); } return out + line; }
function* feed(bs: Booking[]): Generator<string, void> {
  yield* ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//example//bookings//EN"];
  for (const b of bs) {
    const start = new Date(b.start);
    yield "BEGIN:VEVENT"; yield `UID:${b.id}@example.com`; yield `DTSTART:${stamp(start)}`; yield `DTEND:${stamp(new Date(start.getTime() + b.minutes * 60_000))}`;
    yield `SUMMARY:${escape(b.title)}`; if (b.where) yield `LOCATION:${escape(b.where)}`; if (b.note) yield `DESCRIPTION:${escape(b.note)}`;
    if (b.repeat) yield `RRULE:FREQ=${b.repeat.every};COUNT=${b.repeat.count}`; yield "END:VEVENT";
  }
  yield "END:VCALENDAR";
}
if (process.argv[2] === "--help") console.log("usage: calendar-feed FILE"); else process.stdout.write(Array.from(feed(JSON.parse(readFileSync(process.argv[2]!, "utf8")) as Booking[]), fold).join("\r\n") + "\n");
