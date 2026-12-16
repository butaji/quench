function capacity(v) {
    if (v.n > 9) return 1;
    return 0;
}
var a={};
a.n=6;
var b={};
b.n=10.5;
var v=process.argv[2] ? a : b;
console.log(capacity(v));
