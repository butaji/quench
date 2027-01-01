function show(x){ if (x===null||x===undefined) return "null"; if (typeof x=="object") { var o=[]; for (var i=0;i<x.length;i++) o.push(x[i]===undefined?"u":"<"+x[i]+">"); return o.join(",")+"@"+x.index; } return ""+x; }
var T=[[/a(b|bc)d/,"xabcd"],[/(a+)(b+)?c/,"aac abc"],[/(a|ab)(c|bcd)(d*)/,"abcd"],[/^(?:(\d+)|([a-z]+))$/,"abc"],[/(z)((a+)?(b+)?(c))*/,"zaacbbbcac"],[/(a*)*/,"b"],[/(a*)b\1+/,"baaaac"],[/(?=(a+))/,"baaabac"],[/(?=(a+))a*b\1/,"baaabac"],[/(.*?)a(?!(a+)b\2c)\2(.*)/,"baaabaac"],
[/a[a-z]{2,4}/,"abcdefghi"],[/a[a-z]{2,4}?/,"abcdefghi"],[/((a)|(ab))((c)|(bc))/,"abc"],[/\bfoo\b/,"a foo b"],[/\Boo/,"foo"],[/[^\]\-a]+/,"aa]-xyz"],[/(\w+)\s(\w+)/,"hello big world"],[/(ab){2,3}/,"abababab"],[/(ab){2,3}?/,"abababab"],[/x*/,"aaa"],[/a|ab|abc/,"abc"],[/(?:a|ab)(?:c|bcd)$/,"abcd"],[/([a-c]*)c/i,"ABCabc"],[/\x41\u0042/,"xAB"],[/[\d.]+$/,"v1.2.3"],[/^\s+|\s+$/g,"  a b  "],[/"[^"\\]*(?:\\.[^"\\]*)*"/,'say "a\\"b" x'],[/(a{0,2}){3}/,"aaaaaaa"],[/a.c/,"a\nc abc"],[/^b/m,"a\nb"],[/a$/m,"a\nb"],[/(?:x(y)?)+/,"xyx"],[/a{2}/,"caaat"],[/a{,2}/,"a{,2}"],[/[a\-z]+/,"-az"],[/()|/,"z"],[/(\d{1,3})(?=(?:\d{3})+$)/,"1234567"],[/([^,]*),([^,]*)/,"a,b,c"],[/\//,"a/b"],[/[\w-]+@[\w-]+\.com/,"me my-x@site-a.com"],[/(a?)*?b/,"aab"],[/((a)|b)*/,"ab"]];
for (var i=0;i<T.length;i++) console.log(i, show(T[i][0].exec(T[i][1])));
console.log("1234567".replace(/(\d)(?=(\d{3})+$)/g,"$1,"), "aBc".replace(/b/i,"[$&$`$']"), "x-y-z".replace(/-(\w)/g,function(m,a){return a.toUpperCase();}));
console.log("a1b22c".split(/\d+/).join("|"), "abc".split(/(?:)/).join("|"), "aXbxc".split(/x/i).length, "aaa".match(/a/g).length);
var g=/o/g, s="foo boo", m, out=[]; while((m=g.exec(s))) out.push(m.index+":"+g.lastIndex); console.log(out.join(" "));
var long=""; for (var i=0;i<20000;i++) long+="ab"; console.log(/(?:ab)*c/.test(long), /[ab]*$/.exec(long)[0].length, /^(a|b)*$/.test(long.substr(0,8000)));
// patterns made again, among them with other flags; more of them than are kept
var bad=0; for (var i=0;i<1500;i++) if (!new RegExp("x"+i+"$").test("xx"+i) || new RegExp("x"+i+"$").test("y")) bad++;
console.log(bad, /A/i.test("a"), /A/.test("a"), /A/i.test("a"));
// where a match can begin: ends inside the last places, sets, ways of other lengths
var where=["bcd","xabcdef","abcabcd","abc","ab","ccccabcd","xxxxxxxxxabcd","zbcd"], P=[/abcd/,/a?bcd/,/[a-c]{3}d/,/(?:abc|bc|z)d?/,/(^|[^b])cd/,/abc(?=d)/,/abc(?!d)/,/b*cd|zz/];
for (var i=0;i<P.length;i++) { var o=[]; for (var k=0;k<where.length;k++) { var m=P[i].exec(where[k]); o.push(m ? m.index+m[0] : "-"); } console.log(o.join(" ")); }
// A literal scan may cross a line ending and match byte zero or the final byte.
var bytes = "a\n\rbcdefg\x00hij";
console.log(bytes.indexOf("\x00"), bytes.indexOf("ij"), bytes.indexOf("ijk"), bytes.indexOf("", bytes.length));
console.log(/\x00/.exec(bytes).index, /g\x00/.exec(bytes).index, /j/.exec(bytes).index);
// Retrying at a mismatching offset must still verify both ends of a candidate.
var needle = "aaaaaaaaaaaaaaab";
var hay = "aaaaaaaaaaaaaaax" + "zaaaaaaaaaaaaaab" + "a" + needle;
console.log(hay.indexOf(needle), hay.indexOf(needle, 34), "aaa\x00aaa\x00b".indexOf("aaa\x00b"));
console.log(",,a,,b,".replace(/,/g, ""), "a,b,c".replace(/,/, ""), ",,,".replace(/,/g, "").length);
console.log("a\x00b".replace(/\x00/g, ""), "xXx".replace(/x/g, ""), "aabb".replace(/a+/g, ""));
console.log("a,b".replace(/,/g, "$&"), "a,b".replace(/,/g, function() { return "!"; }));
var bytes = "?@\x7f\x80\xbf\xc0\xff";
console.log(bytes.search(/[?]@\x7f/), bytes.search(/@\x7f\x80/), bytes.search(/\x80\xbf\xc0/), bytes.search(/\xbf\xc0\xff/));
// what groups hold after rounds of a loop, and rounds that read nothing
(function () {
var L=[/(?:(a)|b){2}/,/(?:(a)|b){2,3}/,/(?:(a)|(b)|c)+/,/(a*)?b/,/(a*)*/,/(?:a*)*b/,/(?:(a)?b)+/,/(?:(?=(a))ab|a)/,/((a)|b)*?c/,/(?:(x)?(y)?)*z/,/(\1a)+/,/(?:(a)\1?)+b/,/(?<=(a)|(b))c/,/(?:(?:(a)|b)(?:(c)|d)){2}/,/(z)((a+)?(b+)?(c))*/,/(?:(?!(a)b)a|(b))+/,/(?:|a)+b/,/(?:a|b?)*c/,/(?:\b|a){3}b/];
var T=["ab","ba","aab","bbac","abab","ac","bc","cacb","zaacbbbcac","xyz","xzyxz","adbc","bdac","aaab","","aabac"];
for(var i=0;i<L.length;i++)for(var j=0;j<T.length;j++){var m=L[i].exec(T[j]);var o=i+","+j+" ";if(m){o+=m.index;for(var k=0;k<m.length;k++)o+="|"+(m[k]==null?"-":"<"+m[k]+">")}console.log(o)}
})();
// the same pattern with other flags, sticky ones, and patterns made while running
(function () {
  var o = [];
  for (var i = 0; i < 4; i++) {
    var s = /b/y, g = /b/g;
    o.push("abab".replace(/b/, "-"), "abab".replace(/b/g, "-"), s.exec("ab") == null, s.test("ba"), s.lastIndex, g.test("aab"), g.lastIndex);
    o.push(new RegExp("b", i % 2 ? "g" : "").global, "aXbx".replace(new RegExp("x" + i % 2 + "?", "gi"), "."));
  }
  console.log(o.join(" "));
})();

// A call that nobody hears does what it does all the same.
function heard(){var r=/a(b)?/g,o=[];for(var i=0;i<100;i++){r.exec("xxabab");o.push(r.lastIndex);if(i%3==0)o.push(r.exec("abxab"));}return o.join("|");}
function own(){var n=0,x={exec:function(s){n+=s.length;return 1;}};for(var i=0;i<100;i++){x.exec("abc");}return n;}
function mixed(){var l=[/b/g,{lastIndex:0,exec:function(s){this.lastIndex+=s.length;}}],o=[];for(var i=0;i<100;i++){var x=l[i%2];x.exec("abab");o.push(x.lastIndex);}return o.join();}
function late(){var r=/c/g,o=[];for(var i=0;i<100;i++){if(i==60)r.exec=function(s){this.lastIndex=77;};r.exec("abcabc");o.push(r.lastIndex);}return o.join();}
console.log(heard()===undefined, own(), mixed().length, late().length, heard().length);
// how a pattern may be written: letters by number, references in front of their groups, names, and what Node refuses
console.log(/(?<=\u0416\u0417)a/.exec("ЖЗa") !== null, /[\u0400-\u04ff]+/.exec("ab Жук!")[0], /\u{1F600}?x/u.exec("😀x")[0].length > 1, /\cA\101\0/.test("\x01A\x00"), /(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)\10/.test("abcdefghijj"));
console.log(/\k<n>(?<n>a)\2(b)/.exec("ab")[0], /(?:\2b|(a)(b))+/.exec("abbb")[0], /a{,2}|{|]/.exec("x{")[0]);
function refused(all, flags) { for (var i = 0; i < all.length; i++) try { new RegExp(all[i], flags); console.log(all[i], "read"); } catch (e) { console.log(("" + e).replace("SyntaxError: ", "")); } }
refused(["a**", "(?<a>x)(?<a>y)", "a{2,1}", "[b-a]", "(?<=a)*", "(", "a)", "[a", "(?a)", "\\", "(?<1>a)", "(?<n>a)\\k<m>"], "");
refused(["a{", "]", "\\2(a)", "\\01", "[\\d-x]", "\\u{110000}", "\\-", "\\c", "{1}"], "u");
function invalidReceiver(re) {
  try { RegExp.prototype.exec.call(re, "x"); }
  catch (e) { return e instanceof TypeError; }
}
console.log(invalidReceiver({}), invalidReceiver(2), invalidReceiver(null), invalidReceiver("foo"), invalidReceiver({__prog: "fake"}));
var extraField = /foo/g;
extraField.extra = 1;
console.log(extraField.exec("foo")[0]);
