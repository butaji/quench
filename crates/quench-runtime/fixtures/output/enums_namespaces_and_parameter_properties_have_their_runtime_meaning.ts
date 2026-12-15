enum E { A, B, C = A + 10, D = "d" }
const enum Flags { X = 1 << 3, Y = X | 1 }
function shadow(Flags: { Y: number }) { return Flags.Y; }
enum Computed { Len = "abc".length, Next }
enum E { Late = 20 }
namespace N { export const k = 1; export function g() { return k + 1; } export namespace M { export enum Q { R } } }
namespace N { export const k2 = 2; }
namespace A.B.C { export const deep = "deep"; }
class P { constructor(public x: number, protected readonly y = 2, z?: number) {} sum() { return this.x + this.y; } }
class Q extends P { extra = 5; constructor(x: number, private w: string) { super(x); } }
const q = new Q(1, "w");
import alias = N.M;
console.log([E.A, E[1], E.C, E[10], E.D, E.Late, E[20], Flags.Y, Computed.Len, Computed.Next, Computed[4]].join(" "));
console.log([N.k, N.g(), N.M.Q.R, N.M.Q[0], N.k2, A.B.C.deep, alias.Q.R, shadow({ Y: 7 })].join(" "));
console.log([new P(3).sum(), q.sum(), Object.keys(q).join()].join(" "));
// expect: 0 B 10 C d 20 Late 9 3 4 Next
// expect: 1 2 0 R 2 deep 0 7
// expect: 5 3 x,y,extra,w
