// A member without initializer after one that does not fold is its successor, as tsc numbers it
// (tsc 6 accepts a constant variable's initializer here; TS1061 is a type error, which no strip reports).
const b = 1; enum E { A = b, B }
console.log(E.B);
// expect: 2
