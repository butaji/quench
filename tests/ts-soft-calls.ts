const real = Math.sqrt;
function norm(a: number, b: number): number { const s: number = 0.5 + Math.sqrt(a * a + b * b) * 1.5; return s; }
function loop(n: number): number { let s: number = 0.5; for (let i = 0; i < n; i++) s = Math.sqrt(s + 1.25); return s; }
const show = (...xs: any[]) => console.log(xs.map((x) => (Object.is(x, -0) ? "-0" : typeof x === "bigint" ? x + "n" : String(x))).join(" "));
show(norm(3, 4), norm(0.5, 0.25), loop(3000), loop(0));
show(Math.sqrt(-0), Math.sqrt(-1), Math.sqrt(Infinity), Math.sqrt(16), 1 / Math.sqrt(-0), Math.sqrt("9" as any), Math.sqrt(null as any), Math.sqrt(undefined as any));
try { Math.sqrt(4n as any); } catch (e: any) { show(e.name); }
try { Math.sqrt(Symbol() as any); } catch (e: any) { show(e.name); }
const log: string[] = [];
const seen = (n: string, v: any) => ({ valueOf() { log.push(n); return v; } }) as any;
const order: number = 0.5 + seen("a", 2) * seen("b", 3) - seen("c", 4) / Math.sqrt(seen("d", 16));
show(order, log.join(""));
let mixed: number = 0.5; mixed = ("x" as any) + 1 + 2; show(mixed);
mixed = 0.5; mixed = (1 as any) + ("y" as any) + 2.5; show(mixed);
mixed = 0.5; mixed = 0 * -5; show(mixed); mixed = 140737488355327 + 1; show(mixed); mixed = 9007199254740991 * 3 + 1; show(mixed);
try { mixed = (2n as any) * 1.5; } catch (e: any) { show(e.name); }
class P { x: number = 0.5; n: any = 1; get g(): number { log.push("g"); return 2; } set g(v: number) { log.push("s" + v); } 7: number = 1; }
const p = new P(); const h: number = 0.25;
function bump(n: number): void { for (let i = 0; i < n; i++) { p.x += h * 2; p.x -= h; p[7] += h; p["x"] *= 1 + h * 0; } }
bump(2000); show(p.x, p[7]);
p.g += h * 2; p.n += h * 3; show(p.n, log.join("")); p.n = "s"; p.n += h * 4; show(p.n); p.n = 3n;
try { p.n *= h; } catch (e: any) { show(e.name); }
try { (null as any).x += h; } catch (e: any) { show(e.name); }
Math.sqrt = function (this: any, x: number) { return (this === Math ? 100 : 0) + x; };
show(norm(3, 4), loop(3)); (Math as any).sqrt = 5;
try { norm(1, 2); } catch (e: any) { show(e.name); }
Math.sqrt = real; show(norm(3, 4));
(globalThis as any).late = 1; declare let late: number; const read = (): number => late;
show(read(), read()); (globalThis as any).late = 2; show(read()); delete (globalThis as any).late;
try { read(); } catch (e: any) { show(e.name); }
Object.defineProperty(globalThis, "late", { get: () => 7.5, configurable: true }); show(read(), read());
const M = Math; (globalThis as any).Math = { sqrt: (x: number) => -x }; show(norm(3, 4)); (globalThis as any).Math = M; show(norm(3, 4));
