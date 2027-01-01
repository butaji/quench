// Closures and calls
function sumTo(n) {
  let total = 0;
  while (n > 0) {
    total += n;
    n--;
  }
  return total;
}
const obj = {x: 3, y: 4};
obj.x++;
console.log(sumTo(100), obj.x, Math.sqrt(81));
/* truth */
if (!0 && !"" && "ok") { console.log("ok" + 3); } else { console.log("fail"); }
function fact(n) { if (n <= 1) return 1; return n * fact(n - 1); }
console.log(fact(8), -7 % 3, 1 + 2 * 3);
function makeCounter(n) {
  return function(delta) { n += delta; return n; };
}
const count = makeCounter(1);
console.log(count(5), count(-3));
let i = 0, total = 0;
while (i < 30000) {
  if ((i % 2) === 0) { total += i; }
  i++;
}
console.log(total);
console.log(0 || 2, false || 5, "" || "yes", !false, !0, 3 && 5);
const items = [3,4,10];
items[0] += 2;
var sum = 0;
for (let i=0; i < items.length; ++i) {
  sum += items[i];
}
console.log(items.length, items[0], sum);
for (let j=20;j>0;j--) {
  if (j === 5) break;
  sum += j;
}
console.log(sum);
console.log(items[0] ? items[1] : 0, 0 ? count(10) : count(1));
console.log(-1 >>> 0, -9 >> 2, 1 << 31, 1 << 33, 4294967295 ^ 1, 3.75 | 0);
let pos = 0;
console.log(items[pos++], items[pos++], pos);
console.log(typeof pos, typeof obj, typeof count, typeof missing);
let x = 4;
console.log(x, x++, x);
console.log(x + x++);
console.log(x);
console.log(-6 % 2, 1 / (-6 % 2), 0 / 0, 1 / 0, -1 / 0, -0, "s" + (-6 % 2));
console.log(1 / -0, -2 * 0, 1 / (-2 * 0));
function square(x) { return x * x; }
console.log(1 / square(-0), square(1 / 0), square(-1 / 0), square(0 / 0), square(-3));
let v = 4, w = 1;
console.log(++v, --v, v, w = v = 9);
console.log(v += (v = 3), v);
while (--w > 3) ++v;
console.log(w, v);
let link = {next: {next: {next: null}}}, peek;
while ((peek = link.next) != null) link = peek;
console.log(link.next == null);
let j = 0;
console.log(items[j] = (j = 2), items[0], items[2], j);
let rounds=0;
do { rounds++; } while (rounds < 7);
console.log(rounds, +"32", +true, +false, +"", +"bad");
function Box(n) { this.value=n; }
let ns = {Box: Box};
let box = new ns.Box(7);
console.log(box.value);
console.log(items.push(12, 42), items[3], items[4], items.length, items.push());
function Group(name) { this.name = name; Group.all.push(this); }
Group.all = [];
let group = new Group("One");
(function(args) {
  let count = +args[args.length - 1], first = Group.all[0], a = 0, b = 0;
  console.log(first.name + " " + a + " " + b);
})([0]);
let holes = [];
holes[64] = 88;
holes[-1] = 17;
for (let i=0; i<64; i++) holes[i] = i;
console.log(holes[-1], holes[0], holes[1], holes[63], holes[64], holes[65]);
function scoped(arg) {
  function read() { return later + arg + index; }
  var arg;
  for (var index = 0; index < 3; index++) {}
  if (arg) { var later = 7; }
  var later;
  return read();
}
console.log(scoped(4), scoped(6));
function split() {
  var first = Math.max(2, 3), second = [1, 4], last = first + second[1];
  function inner() { var last = 9; return last; }
  return last + inner();
}
console.log(split());
console.log(Math.round(-1.5), Math.round(-0.5), Math.round(0.49999999999999994), Math.round(0.5), Math.round(1.5));

var skipSum = 0;
for (var k = 0; k < 6; k++) { if (k == 2 || k == 4) continue; skipSum += k; }
var inf = 0;
for (;;) { inf++; if (inf < 3) continue; break; }
var bits = 1;
bits <<= 3; bits |= 5; bits &= 11; bits ^= 2; bits >>= 1;
var u = -1; u >>>= 28;
var m = 17; m %= 5;
var bag = { a: 1, b: 2 };
delete bag["a"];
var arr = new Array();
arr[5] = 9;
var str = "Hello";
console.log(skipSum, inf, bits, u, m, bag["a"], arr instanceof Array, arr.length, str.length, str[1], str.charAt(4), str.charCodeAt(0), str.substr(1, 3), str.substring(2, 4), String.fromCharCode(65, 66), parseInt("ff", 16));
var growing = [3, 4, 5];
console.log(growing.length);
growing[8] = 1;
console.log(growing.length);
var depth = function() {
  var recur;
  return (recur = function(n) {return n ? 1 + recur(n-1) : 0;}, recur(5));
}();
var reEq = /=/, reQ = /'/g, reCap = /(a+)(b+)/i;
var reM = reCap.exec("xAABBy");
console.log(reEq.test("a=b"), reQ.source, reCap.test("xAABBy"), reM[0], reM[1], reM[2], reM.index);
console.log("foo12bar34".replace(/\d+/g, "[$&]"), "a, b;c".split(/[,;]\s*/).join("|"), "hello world".search(/w/));
console.log("ab12cd34".match(/\d+/g).join("-"), new RegExp("x+", "i").test("aXXb"));
console.log(depth);
function makeArr() { return [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]; }
var ca = makeArr(), cb = makeArr();
ca[0] = 99;
ca.push(10);
ca[20] = 7;
ca[1] = undefined;
var mx = [1, ca[0], 3];
console.log(ca !== cb, ca[0], cb[0], ca.length, cb.length, ca[10], cb[10], ca[1], cb[1], mx[1]);
var reOpt = /(a)?(b)/.exec("zb");
console.log(reOpt[0], reOpt[1] === undefined, reOpt[2], reOpt.length, reOpt.index, reOpt.input);
console.log("abc".replace(/z/, "x"), "abc".replace(/z/g, "x"), "a1b2".replace(/\d/, "X"), "a1b2".replace(/\d/g, ""), "a1b2".replace(/(\d)/g, "$$$1&"), "a1b2".replace(/\d/g, function(m){ return m + "!"; }));
function sumPair(a, b) { return a + b; }
for (var pairIndex = 0; pairIndex < 10000; ++pairIndex) sumPair(1, 2);
console.log(sumPair(0.5, 1.25), sumPair(1, 1.25), sumPair(1.5, 3), sumPair(1, "1"), sumPair("1", 1), sumPair(true, 2), sumPair("a", "b"));
// Names used in front of their declarations, with functions inside standing first.
function namesT(){ (function(){var q=1; return q})(); var b=function(){return zz}; var zz=8; var r=b(); if(r){(function(){function inner(){}; var o1=1, o2=2;})()} return r+u1(); function u1(){return hoisted===undefined?1:2} var hoisted=3; } console.log(namesT());
function namesV(){ return typeof later1+typeof later2+typeof later3; for(var later1 in {}){} for(var later2=0,later3=1;;){break} } var later1=1,later2=2,later3=3; console.log(namesV());
function namesW(){ var a=(function(){ return arguments.length })(1,2,3), b=arguments.length; return a+b } console.log(namesW(9));
function namesF(a){ var t=typeof g; if(a){ var x=1; function h(){return 5} } for(var i=0,j=2;i<1;i++){} function g(){return x+j} return t+g()+ (typeof arguments)+arguments.length; }
function namesK(){ return z; var z=3, y=function(){var q=1, r=2; return q+r}, w=4; } console.log(namesK());
function namesM(){ function a(){return b()+c} const c=7; let b=function(){return c*2}, e=9; return a()+e } console.log(namesM());
function namesN(){ var a=[1,2,{b:3,c:4}], b=a[2], c={x:function(){var u=1,v=2;return u+v},y:6}, d=c.x(); return a.length+b.b+d+c.y } console.log(namesN());
// What is compared with null.
var nullA = null, nullB = {}, nullU; console.log(nullA==null,nullB==null,nullA!=null,nullB!==null,nullU==null,(nullB.x==null)); if(nullA===null)console.log("q"); if(nullB!=null)console.log("w"); var nullC; console.log(nullB==(nullC=null),nullC==null); function nullF(l,r){return l===null?1:2} console.log(nullF(null),nullF(nullB)); 

// An operand keeps the value it had, whatever the rest of the expression writes.
function f(a,b){return a+","+b}
function g(i,a,o){var x=i,r=[];r.push(x+(x=5));r.push(x+x++);r.push(x++ + x);r.push(f(x,x++));r.push(f(x,x=9));r.push(a[x-9]+a[x=1]);
x=0;r.push(a[x]+a[++x]);r.push(a[x][x=0]);x=1;a[x]=x=2;r.push(a.join());x=0;a[x]=x+a[x+1];r.push(a.join());x=0;a[x++]=x;r.push(a.join());
r.push(x-(i?x=3:4)*x);x=1;r.push(x*(i&&(x=7))+x);r.push(x<(x=2));r.push(x>(x=1));r.push(x in a);r.push(x==(x=4));r.push(x===x);
var q=o;r.push(q.m(q=null,1));q=o;r.push(q.v+(q={v:3}).v);r.push(q[q.v>2?"v":"w"]);x=2;x=x*x+x;r.push(x);r.push([x,x++,x].join());r.push((x,x)+x);r.push(-x+x);r.push(x+(function(){return x})());
for(x=0;x<3;x++)r.push(x-x+x);var c=r;(c=c.concat(1)).push(2);r.push(c.length-r.length);r.push(x||(x=1)+x);r.push((x&&x)+(x=1));return r}
for(var k=0;k<300;k++)var z=g(1,[10,20,30],{m:function(a,b){return this.v+b},v:6}).join("|");console.log(z);console.log(g(0,[1,2],{m:function(){return 1},v:0}).join("|"));

// A whole number and the same fraction are one value: sums that meet both, texts between them, and what is no number.
function sums(a,b){ return [a+b,a-b,a*b,b-a,(a+b)*a,1/(a*b)].join() }
var mixed=[1,0.5,0,-0,2,1.5,"7",4,true,-3,1e15,0.1], mixedOut=""; for(var mi=0;mi<4000;mi++){ var ml=sums(mixed[mi%12],mixed[(mi*7+(mi>>5))%12]); if(mi>3980)mixedOut+=ml+"|" } console.log(mixedOut);
// A place where fractions come: whole numbers that stood there or come later are the same numbers still.
function mixedPlaces(n) {
  var list = [], point = { x: 0, y: n };
  for (var i = 0; i < 6; i++) list[i] = i;
  for (var i = 0; i < n; i++) list[i] = list[i + 1] * 0.5;
  list[n] = 7;
  point.x = point.y / 4;
  point.y = 2;
  console.log(list[0], list[1], list[5], list[n] === 7, list[9], [4, 5, 6][list[1]], point.x, list[point.y], typeof list[2]);
}
mixedPlaces(3);
function codes(text, n) {
  var letters = 0, missing = 0;
  for (var i = 0; i < n; i++) {
    var c = text.charCodeAt(i);
    if (c >= 97 && c <= 122) letters++;
    else if (c !== c) missing++;
  }
  return letters * 100 + missing;
}
console.log(codes('ab1c', 7), codes('', 2));
console.log("a1b2".replace(/(?<=(?<d>\d)\w)/g, "|"), /(?<=\$)\d+/.exec("$42")[0], /x.y/s.test("x\ny"), /(?<n>b)\k<n>/.exec("abb").groups.n);
console.log(/(?<=(\d))x/d.exec("1x").indices[1][0], "aaa".replace(/(?<n>a)/y, function (m, n, o, s, g) { return g.n + o; }), /a.b/s.flags);
console.log(/a/uy.flags, /a/gu.unicode, new RegExp("a", "dgimsuy").flags);
function RE_ERR(p, f) { try { new RegExp(p, f); return "ok"; } catch (e) { return ("" + e).replace("SyntaxError: ", ""); } }
console.log(RE_ERR("*", ""), "|", RE_ERR("[z-a]", ""), "|", RE_ERR("\\q", "u"), "|", RE_ERR("(?<a>x)(?<a>y)", ""));
console.log("\a\z\x41\u0042\u{43}\
" + 'D' === "azABCD", "\v".charCodeAt(0), 0x1F + .5 + 1e3);
// What one of two ways leaves is no copy of a local that could go.
function ways(w, a, o) { console.log(w ? 1 : w, 2, a || w, 3, a && w, o[w ? a : w], (w ? 1 : w) + 2); }
ways(3, 1, [4, 5, 6]); ways(0, 2, [4, 5, 6]);
// Who turns an array into a text asks how long it is.
function joined(a) { a[0] = 5; return a.join("-"); }
var late = []; for (let i = 0; i < 3; i++) late[i] = i;
console.log(joined([]), joined([]), late.join(), late.indexOf(2));
// A call as one of two values, in a loop.
for (let i = 0; i < 3; i++) console.log(i < 1 ? joined([i]) : 7, i ? Math.round(i) : i);
// A whole sum that has become too long for a word is a number like any other.
let long = 140737488355327; long += 1;
console.log(long, long + 1, long + long, long - 1, long * 3, long / 2, long % 7, long | 5, -long, Math.floor(long), long > 1, long + "x");
// An array that was made with elements gets more by push, and one of them is asked for by its place.
var pushed = [0, "a"]; for (let i = 0; i < 5; i++) pushed.push(i);
console.log(pushed[1], pushed[3], pushed[6]);
// What is no object may be a fraction too, and has nothing under a name.
function plus(v) { return v.x + 1; }
for (let i = 0; i < 2; i++) console.log(plus({x: i})); console.log(plus(6 / 0));
for (let i = 0; i < 3; i++) { [], (i == i ? i * i : 6); if (i % 2 == 1) console.log(i); }
// A block that is protected sees what was not set on the way to it.
var half = {}; if (joined([]) == "x") half.x = 1; try { console.log(half.x); } catch (e) {}
// The text of an object tells nothing of it, so none has to keep who it is.
console.log("" + {x: undefined, y: joined([])}, String({x: 1}));
