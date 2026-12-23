// A function whose types are in its text is compiled as one without them is.
interface Body { mass: number; tags: number[] }
class Sum { constructor(public start: number) {} over(b: Body, n: number): number { let s: number = this.start; for (let i: number = 0; i < n; i++) s += b.mass * (i as number); return s; } }
function plain<T extends Body>(b: T, n: number): number { let s: number = 0; for (let i = 0; i < n; i++) s += b.mass * i; return s; }
const b: Body = { mass: 0.5, tags: [] }, sum = new Sum(0);
function round(run: (n: number) => number): number {
  const start = Date.now();
  for (let i = 0; i < 5; i++) if (run(4000) !== 3999000) throw new Error("wrong answer");
  return Date.now() - start;
}
for (const run of [(n: number) => plain(b, n), (n: number) => sum.over(b, n)]) {
  const first = Math.max(round(run), round(run));
  let rounds = 0;
  while (round(run) * 3 > first) if (++rounds === 400) throw new Error("typed code was not compiled");
}

function spin(b: Body, n: number): number { const start = Date.now(); let s: number = 0; for (let i: number = 0; i < n; i++) s += b.mass * (i as number); if (s !== n * (n - 1) / 4) throw new Error("wrong sum"); return Date.now() - start; }
const few = Math.max(1, spin({ mass: 0.5, tags: [] }, 20000));
spin({ mass: 0.5, tags: [] }, 2000000); // the loop is compiled in this run, so only the next one is timed
const many = spin({ mass: 0.5, tags: [] }, 2000000);
if (many * 2 > few * 100) throw new Error("a typed loop was not compiled: " + [few, many]);
print("ts hot types ok");
