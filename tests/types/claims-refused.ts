"use sound";
class Box { n: number = 1 }
type Fn = { run(): void };
type Many<T> = { of: T };
const held: { v: number | string } = { v: 1 };
const a = JSON.parse("{}") as Box; // refused
const b = JSON.parse("{}") as Fn; // refused
const c = JSON.parse("{}") as Many<number>; // refused
const d = held as { v: number }; // refused
function f<Named>(x: string): Named { return JSON.parse(x) as Named; } // refused
function g(): void { type Here = { n: number }; const x = JSON.parse("1") as Here; console.log(x.n); } // refused
function h(JSON: { parse(t: string): unknown }): { n: number } { return JSON.parse("1") as { n: number }; } // refused
const RATES = { low: 1 };
function k(RATES: { high: number }, x: string): "high" { return x as keyof typeof RATES; } // refused
