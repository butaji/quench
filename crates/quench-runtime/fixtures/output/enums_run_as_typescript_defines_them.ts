enum Color { Red, Green = 5, Blue }
enum S { A = "a", C = A }
enum Bits { R = 1 << 0, W = 1 << 1, RW = R | W, Not = ~W }
const base = 10;
enum Dyn { X = base * 2, Y = X + 1 }
enum Color { Black = 100 }
declare enum Gone { Q }
const enum K { One = 1, Two }
function f() { enum Local { P, Q } return Local.Q + Local[0]; }
console.log(JSON.stringify(Color), JSON.stringify(S), JSON.stringify(Bits));
console.log(JSON.stringify(Dyn), K.Two, f(), typeof Gone);
// expect: {"0":"Red","5":"Green","6":"Blue","100":"Black","Red":0,"Green":5,"Blue":6,"Black":100} {"A":"a","C":"a"} {"1":"R","2":"W","3":"RW","R":1,"W":2,"RW":3,"Not":-3,"-3":"Not"}
// expect: {"20":"X","21":"Y","X":20,"Y":21} 2 1P undefined
