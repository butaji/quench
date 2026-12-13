'use strict'; function f() { return this?.b.c; }
     function g(o) { return o?.b.c; }
     throw String(f()) + ' ' + String(g(undefined)) + ' ' + String(g({b: {c: 7}}));