import Main, * as L from "./lib.ts";
import * as R from "./re.ts";
import Anon from "./anon.ts";
import { lib } from "./re.ts";
import type * as Ty from "./lib.ts";
const t: L.T = { a: L.n };
const i: Ty.I = { b: L.f(t.a) };
const c: L.C = new L.C();
const m: Main = new Main();
const d: L.default = new L.default();
const e: R.E = R.E.B;
const x: lib.T = { a: R.lib.n };
import Renamed, { C as Cee } from "./lib.ts";
import { x as one } from "./s.ts";
import { b as five } from "./p.ts";
import { number1 as nine, type E1 } from "./r.ts";
class More extends Renamed { more: number = 1; }
class Dee extends Cee { d: number = 1; }
const nought: E1 = nine;
const all = [t.a, i.b, c.v, m.w, d.w, e, x.a, R.own, R.f(3), new Anon().z, lib.E.A, new More().w, new Dee().v, one, five, nought].join();
if (all !== "1,f1,2,w,w,1,1,9,f3,3,0,w,2,1,5,1") throw new Error(all);
console.log("holds");
