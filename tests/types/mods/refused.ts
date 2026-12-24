import Main, * as L from "./lib.ts";
import * as P from "./p.ts";
import { x } from "./s.ts";
import { b } from "./p.ts";
import { x as hidden } from "./p.ts"; // refused
const a1: string = x; // refused
const a2: string = b; // refused
const a3: string = L.n; // refused
const a4: L.Nope = 1; // refused
const a5 = L.T; // refused
const a6 = P.x; // refused
const a7: Main = new L.C(); // refused
const a8: L.T = { a: "x" }; // refused
L.n = 2; // refused
class A9 extends Main { w: number = 1; } // refused
const a10: P.y = 1; // refused
const a11: string = L.f; // refused
import { Based } from "./base.ts";
type Id = number;
class SubBased extends Based { }
const four: Id = 4;
new SubBased(four); // refused
new SubBased("a");
