// The inner loop of wide changes sixty fields of an object, so its unit passes a place and a value for each: any number of them must run compiled.
// Once it does, a field costs about what it costs in narrow, which runs next to it, however busy the machine is.
const o = {
  v0: 0, v1: 1, v2: 2, v3: 3, v4: 4, v5: 5, v6: 6, v7: 7, v8: 8, v9: 9, v10: 10, v11: 11,
  v12: 12, v13: 13, v14: 14, v15: 15, v16: 16, v17: 17, v18: 18, v19: 19, v20: 20, v21: 21, v22: 22, v23: 23,
  v24: 24, v25: 25, v26: 26, v27: 27, v28: 28, v29: 29, v30: 30, v31: 31, v32: 32, v33: 33, v34: 34, v35: 35,
  v36: 36, v37: 37, v38: 38, v39: 39, v40: 40, v41: 41, v42: 42, v43: 43, v44: 44, v45: 45, v46: 46, v47: 47,
  v48: 48, v49: 49, v50: 50, v51: 51, v52: 52, v53: 53, v54: 54, v55: 55, v56: 56, v57: 57, v58: 58, v59: 59,
};
function wide(rounds) {
  for (let i = 0; i < rounds; i++) for (let j = 0; j < 4; j++) {
    o.v0 = (o.v0 + j) & 1023; o.v1 = (o.v1 + j) & 1023; o.v2 = (o.v2 + j) & 1023; o.v3 = (o.v3 + j) & 1023; o.v4 = (o.v4 + j) & 1023;
    o.v5 = (o.v5 + j) & 1023; o.v6 = (o.v6 + j) & 1023; o.v7 = (o.v7 + j) & 1023; o.v8 = (o.v8 + j) & 1023; o.v9 = (o.v9 + j) & 1023;
    o.v10 = (o.v10 + j) & 1023; o.v11 = (o.v11 + j) & 1023; o.v12 = (o.v12 + j) & 1023; o.v13 = (o.v13 + j) & 1023; o.v14 = (o.v14 + j) & 1023;
    o.v15 = (o.v15 + j) & 1023; o.v16 = (o.v16 + j) & 1023; o.v17 = (o.v17 + j) & 1023; o.v18 = (o.v18 + j) & 1023; o.v19 = (o.v19 + j) & 1023;
    o.v20 = (o.v20 + j) & 1023; o.v21 = (o.v21 + j) & 1023; o.v22 = (o.v22 + j) & 1023; o.v23 = (o.v23 + j) & 1023; o.v24 = (o.v24 + j) & 1023;
    o.v25 = (o.v25 + j) & 1023; o.v26 = (o.v26 + j) & 1023; o.v27 = (o.v27 + j) & 1023; o.v28 = (o.v28 + j) & 1023; o.v29 = (o.v29 + j) & 1023;
    o.v30 = (o.v30 + j) & 1023; o.v31 = (o.v31 + j) & 1023; o.v32 = (o.v32 + j) & 1023; o.v33 = (o.v33 + j) & 1023; o.v34 = (o.v34 + j) & 1023;
    o.v35 = (o.v35 + j) & 1023; o.v36 = (o.v36 + j) & 1023; o.v37 = (o.v37 + j) & 1023; o.v38 = (o.v38 + j) & 1023; o.v39 = (o.v39 + j) & 1023;
    o.v40 = (o.v40 + j) & 1023; o.v41 = (o.v41 + j) & 1023; o.v42 = (o.v42 + j) & 1023; o.v43 = (o.v43 + j) & 1023; o.v44 = (o.v44 + j) & 1023;
    o.v45 = (o.v45 + j) & 1023; o.v46 = (o.v46 + j) & 1023; o.v47 = (o.v47 + j) & 1023; o.v48 = (o.v48 + j) & 1023; o.v49 = (o.v49 + j) & 1023;
    o.v50 = (o.v50 + j) & 1023; o.v51 = (o.v51 + j) & 1023; o.v52 = (o.v52 + j) & 1023; o.v53 = (o.v53 + j) & 1023; o.v54 = (o.v54 + j) & 1023;
    o.v55 = (o.v55 + j) & 1023; o.v56 = (o.v56 + j) & 1023; o.v57 = (o.v57 + j) & 1023; o.v58 = (o.v58 + j) & 1023; o.v59 = (o.v59 + j) & 1023;
  }
}
const p = { a: 0, b: 1, c: 2, d: 3 };
function narrow(rounds) {
  for (let i = 0; i < rounds; i++) for (let j = 0; j < 4; j++) {
    p.a = (p.a + j) & 1023; p.b = (p.b + j) & 1023; p.c = (p.c + j) & 1023; p.d = (p.d + j) & 1023;
  }
}
const took = (f, rounds) => { const t = performance.now(); f(rounds); return performance.now() - t; };
const start = performance.now();
let good = 0;
while (good < 30 && performance.now() - start < 20000) good = took(wide, 1000) < 3 * took(narrow, 15000) ? good + 1 : 0;
if (good < 30) throw new Error("a wide loop never ran compiled");
console.log("ok");
