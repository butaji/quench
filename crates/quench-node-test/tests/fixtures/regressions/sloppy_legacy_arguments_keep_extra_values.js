function sloppyOne(a) { return reflects(); }
function reflects() { return sloppyOne.arguments.length; }
let s = 0; for (let n = 0; n < 3000; n++) s += sloppyOne(1, 2, 3);
console.log(s);
