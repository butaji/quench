// OPS_PER_ITER=1000000
// Primitive: regexp.js regexp operations: literal-prefix search (re0-style), character classes with quantifiers, alternation (re21), one capture group (Fnsnev/(\d+.\d+)) and global whitespace replace (re14). One op = one exec, test or replace call (5 per round, 200000 rounds per outer iteration).
var reLiteral = /uggc:\/\//;
var reClass = /[A-Za-z]+[0-9]+/;
var reAlt = /ybnqrq|pbzcyrgr/;
var reCapture = /Fnsnev\/(\d+\.\d+)/;
var reWs = /\s+/g;
var inputs = [
  "uggc://jjj.snprobbx.pbz/ybtva.cuc",
  "Zbmvyyn/5.0 (Jvaqbjf; H; Jvaqbjf AG 5.1; ra-HF) NccyrJroXvg/528.9 Puebzr/2.0.157.0 Fnsnev/528.9",
  "qqqq, ZZZ q, llll  ",
  "pyvpx 123 vachggrkg QBZPbageby ybnqrq",
  "Fubpxjnir Synfu 9.0  e115",
  "  leading and trailing   spaces  ",
  "/ZlFcnprUbzrcntr/Vaqrk-FvgrUbzr,10000000",
  "ybnqrq first then pbzcyrgr",
  "x=1&y=22; sevraqfgre_ynat=abc",
  "CersreerqPhygher=ra-HF; Fnsnev/528.9"
];
function runIter() {
  var h = 0;
  for (var r = 0; r < 200000; r++) {
    var s = inputs[r % 10];
    var m1 = reLiteral.exec(s);
    h = (h * 31 + (m1 === null ? -1 : m1.index)) | 0;
    var m2 = reClass.exec(s);
    h = (h * 31 + (m2 === null ? -1 : m2.index)) | 0;
    h = (h * 31 + (m2 === null ? 0 : m2[0].length)) | 0;
    h = (h * 31 + (reAlt.test(s) ? 1 : 0)) | 0;
    var m4 = reCapture.exec(s);
    h = (h * 31 + (m4 === null ? -1 : m4.index)) | 0;
    h = (h * 31 + (m4 === null ? 0 : m4[1].length)) | 0;
    var t5 = s.replace(reWs, "_");
    h = (h * 31 + t5.length) | 0;
  }
  return h;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p16_regexp_exec " + sum);
