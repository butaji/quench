// Helpers that a compiled unit calls keep their own names: a switch with many cases makes its table of cases when it is compiled.
function step(op, o) {
  let a = o.a, b = o.b;
  switch (op) {
    case 0: for (let k = 0; k < 3; k++) { o.a = (a + 0 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70000) o.c++; a = o.a; b = o.b; } break;
    case 1: for (let k = 0; k < 3; k++) { o.a = (a + 1 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70001) o.c++; a = o.a; b = o.b; } break;
    case 2: for (let k = 0; k < 3; k++) { o.a = (a + 2 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70002) o.c++; a = o.a; b = o.b; } break;
    case 3: for (let k = 0; k < 3; k++) { o.a = (a + 3 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70003) o.c++; a = o.a; b = o.b; } break;
    case 4: for (let k = 0; k < 3; k++) { o.a = (a + 4 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70004) o.c++; a = o.a; b = o.b; } break;
    case 5: for (let k = 0; k < 3; k++) { o.a = (a + 5 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70005) o.c++; a = o.a; b = o.b; } break;
    case 6: for (let k = 0; k < 3; k++) { o.a = (a + 6 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70006) o.c++; a = o.a; b = o.b; } break;
    case 7: for (let k = 0; k < 3; k++) { o.a = (a + 7 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70007) o.c++; a = o.a; b = o.b; } break;
    case 8: for (let k = 0; k < 3; k++) { o.a = (a + 8 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70008) o.c++; a = o.a; b = o.b; } break;
    case 9: for (let k = 0; k < 3; k++) { o.a = (a + 9 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70009) o.c++; a = o.a; b = o.b; } break;
    case 10: for (let k = 0; k < 3; k++) { o.a = (a + 10 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70010) o.c++; a = o.a; b = o.b; } break;
    case 11: for (let k = 0; k < 3; k++) { o.a = (a + 11 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70011) o.c++; a = o.a; b = o.b; } break;
    case 12: for (let k = 0; k < 3; k++) { o.a = (a + 12 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70012) o.c++; a = o.a; b = o.b; } break;
    case 13: for (let k = 0; k < 3; k++) { o.a = (a + 13 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70013) o.c++; a = o.a; b = o.b; } break;
    case 14: for (let k = 0; k < 3; k++) { o.a = (a + 14 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70014) o.c++; a = o.a; b = o.b; } break;
    case 15: for (let k = 0; k < 3; k++) { o.a = (a + 15 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70015) o.c++; a = o.a; b = o.b; } break;
    case 16: for (let k = 0; k < 3; k++) { o.a = (a + 16 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70016) o.c++; a = o.a; b = o.b; } break;
    case 17: for (let k = 0; k < 3; k++) { o.a = (a + 17 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70017) o.c++; a = o.a; b = o.b; } break;
    case 18: for (let k = 0; k < 3; k++) { o.a = (a + 18 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70018) o.c++; a = o.a; b = o.b; } break;
    case 19: for (let k = 0; k < 3; k++) { o.a = (a + 19 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70019) o.c++; a = o.a; b = o.b; } break;
    case 20: for (let k = 0; k < 3; k++) { o.a = (a + 20 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70020) o.c++; a = o.a; b = o.b; } break;
    case 21: for (let k = 0; k < 3; k++) { o.a = (a + 21 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70021) o.c++; a = o.a; b = o.b; } break;
    case 22: for (let k = 0; k < 3; k++) { o.a = (a + 22 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70022) o.c++; a = o.a; b = o.b; } break;
    case 23: for (let k = 0; k < 3; k++) { o.a = (a + 23 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70023) o.c++; a = o.a; b = o.b; } break;
    case 24: for (let k = 0; k < 3; k++) { o.a = (a + 24 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70024) o.c++; a = o.a; b = o.b; } break;
    case 25: for (let k = 0; k < 3; k++) { o.a = (a + 25 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70025) o.c++; a = o.a; b = o.b; } break;
    case 26: for (let k = 0; k < 3; k++) { o.a = (a + 26 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70026) o.c++; a = o.a; b = o.b; } break;
    case 27: for (let k = 0; k < 3; k++) { o.a = (a + 27 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70027) o.c++; a = o.a; b = o.b; } break;
    case 28: for (let k = 0; k < 3; k++) { o.a = (a + 28 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70028) o.c++; a = o.a; b = o.b; } break;
    case 29: for (let k = 0; k < 3; k++) { o.a = (a + 29 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70029) o.c++; a = o.a; b = o.b; } break;
    case 30: for (let k = 0; k < 3; k++) { o.a = (a + 30 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70030) o.c++; a = o.a; b = o.b; } break;
    case 31: for (let k = 0; k < 3; k++) { o.a = (a + 31 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70031) o.c++; a = o.a; b = o.b; } break;
    case 32: for (let k = 0; k < 3; k++) { o.a = (a + 32 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70032) o.c++; a = o.a; b = o.b; } break;
    case 33: for (let k = 0; k < 3; k++) { o.a = (a + 33 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70033) o.c++; a = o.a; b = o.b; } break;
    case 34: for (let k = 0; k < 3; k++) { o.a = (a + 34 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70034) o.c++; a = o.a; b = o.b; } break;
    case 35: for (let k = 0; k < 3; k++) { o.a = (a + 35 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70035) o.c++; a = o.a; b = o.b; } break;
    case 36: for (let k = 0; k < 3; k++) { o.a = (a + 36 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70036) o.c++; a = o.a; b = o.b; } break;
    case 37: for (let k = 0; k < 3; k++) { o.a = (a + 37 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70037) o.c++; a = o.a; b = o.b; } break;
    case 38: for (let k = 0; k < 3; k++) { o.a = (a + 38 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70038) o.c++; a = o.a; b = o.b; } break;
    case 39: for (let k = 0; k < 3; k++) { o.a = (a + 39 + k) | 0; o.b = (b ^ o.a) & 65535; if (o.b === 70039) o.c++; a = o.a; b = o.b; } break;
  }
  return o.a;
}
const o = { a: 1, b: 2, c: 0 };
for (let i = 0; i < 2000; i++) step((i * 7) % 40, o);
if (o.a !== 123000 + 1 || o.c !== 0) throw new Error('wrong: ' + JSON.stringify(o));
console.log('js switch unit ok');
