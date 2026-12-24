// Data: records in maps, sets and arrays; a queue, a cache, a graph and a class tree; JSON in and out.
import { existsSync } from "node:fs";
interface Task { id: string; needs: string[]; cost: number; tags?: Set<string> }
const text = `[{"id":"build","needs":["fetch","lint"],"cost":3.5},{"id":"fetch","needs":[],"cost":1},{"id":"lint","needs":["fetch"],"cost":2,"extra":{"deep":[1,null,true,"\\u00e9"]}}]`;
const tasks = (JSON.parse(text) as Task[]).map((t) => ({ ...t, tags: new Set(t.needs) })), byId = new Map(tasks.map((t) => [t.id, t] as const));
abstract class Store<T> { protected rows: T[] = []; abstract key(row: T): string; add(row: T): this { this.rows.push(row); return this; } get size() { return this.rows.length; } find(k: string) { return this.rows.find((r) => this.key(r) === k); } }
class TaskStore extends Store<Task> { static made = 0; #seen = new Map<string, number>(); constructor(private readonly limit = 10) { super(); TaskStore.made++; } key(t: Task) { this.#seen.set(t.id, (this.#seen.get(t.id) ?? 0) + 1); return t.id; } get hits() { return [...this.#seen.values()].reduce((a, b) => a + b, 0); } override add(t: Task) { if (this.size >= this.limit) throw new RangeError("full"); return super.add(t); } }
const store = new TaskStore(); for (const t of tasks) store.add(t);
const order: string[] = [], state = new Map<string, 1 | 2>();
const visit = (id: string): void => { if (state.get(id) === 2) return; if (state.has(id)) throw new Error(`cycle at ${id}`); state.set(id, 1); byId.get(id)?.needs.forEach(visit); state.set(id, 2); order.push(id); };
for (const id of [...byId.keys()].sort()) visit(id);
const cache = new Map<number, number>(), fib = (n: number): number => { if (n < 2) return n; const had = cache.get(n); if (had !== undefined) return had; const v = fib(n - 1) + fib(n - 2); cache.set(n, v); return v; };
const groups = tasks.reduce<Record<string, Task[]>>((g, t) => { (g[t.cost > 1.5 ? "slow" : "quick"] ??= []).push(t); return g; }, {});
const heap: number[] = []; for (const n of [5, 3, 8, 1, 9, 2]) { heap.push(n); for (let i = heap.length - 1; i > 0;) { const p = (i - 1) >> 1; if (heap[p] <= heap[i]) break; [heap[p], heap[i]] = [heap[i], heap[p]]; i = p; } }
const grid = Array.from({ length: 3 }, (_, y) => Array.from({ length: 3 }, (_, x) => x * y)), sum = grid.flat().reduce((a, b) => a + b);
let hash = 2166136261; for (let i = 0; i < text.length; i++) hash = Math.imul(hash ^ text.charCodeAt(i), 16777619) >>> 0;
const { slow = [], ...others } = groups, [first, , last = null] = order, copy = structuredClone({ a: [1, { b: 2 }] });
const spent = tasks.map((t) => t.cost).sort((a, b) => b - a).slice(0, 2), bytes = new Uint8Array([1, 2, 3]).map((b) => b << 1);
delete (others as any).none; const frozen = Object.freeze({ k: 1 }), merged = Object.assign({}, frozen, { z: undefined });
console.log(order.join(" > "), fib(30), store.find("lint")?.cost, store.hits, TaskStore.made, existsSync("."));
console.log(JSON.stringify({ slow: slow.map((t) => t.id), others: Object.keys(others), first, last, sum, hash, spent, bytes: [...bytes], copy, merged, has: "k" in merged, some: spent.some((n) => n > 3), every: spent.every(Number.isFinite), at: spent.indexOf(2), inc: order.includes("lint"), max: Math.max(...spent), min: Math.min(...spent), avg: +(sum / 3).toFixed(1), keys: Object.fromEntries(byId.keys().map((k, i) => [k, i])) }, null, 2));
process.exitCode = heap[0] === 1 && order.splice(1, 1).length === 1 ? 0 : 1;
