// TypeScript erases `!`, `as`, `satisfies` and `<T>` at run time: a call through one
// keeps `this`, `typeof` through one tolerates a missing name, and an anonymous
// function under one takes its binding's name.
const obj = { v: 7, m() { return this?.v; } };
console.log(obj.m!(), (obj.m as any)(), (<any>obj.m)(), (obj.m satisfies Function)(), obj['m']!());
console.log(typeof (missingName as any), typeof missingName!, typeof (<any>missingName));
const f = (() => 1) as () => number;
const g = (function () {}) satisfies Function;
console.log(f.name, g.name);
// expect: 7 7 7 7 7
// expect: undefined undefined undefined
// expect: f g
