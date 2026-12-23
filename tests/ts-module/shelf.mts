import { early, turn } from "./main.mts";
export interface Body { mass: number }
export let count: number = 0;
export let box: { mass: number } = { mass: 1 };
export function sum(b: Body, n: number): number { count++; let s: number = 0; for (let i: number = 0; i < n; i++) s += b.mass * i; return s; }
export function swap(): void { box = { mass: box.mass + 1 }; }
export function back(n: number): number { return n === 0 ? turn : back(n - 1); }
export let caught: string = "";
try { early; } catch (e) { caught = (e as Error).name; }
export function loose(this: any): boolean { return this === undefined; }
export default class Total { #t: number = 0; add(b: Body, n: number): number { this.#t += sum(b, n) * 0.5; return this.#t; } }
