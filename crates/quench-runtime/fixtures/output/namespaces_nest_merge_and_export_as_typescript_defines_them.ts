namespace Outer { export namespace Inner { export const x = 4; } }
namespace Outer { export const y = Outer.Inner.x + 1; }
namespace P.Q { export const r = "r"; const hidden = 1; export function s() { return hidden + 1; } }
console.log([Outer.Inner.x, Outer.y, P.Q.r, P.Q.s()].join(" "));
// expect: 4 5 r 2
