// A pattern is compiled to steps once: captures, loops, look-arounds and backtracking keep their order and undo themselves.
const rows = [
  [/(a|ab)(c|bcd)(d*)/, "abcd", "0:abcd,a,bcd,"],
  [/(?:(a)|b)*/, "ab", "0:ab,"],
  [/(z)((a+)?(b+)?(c))*/, "zaacbbbcac", "0:zaacbbbcac,z,ac,a,,c"],
  [/(?=(a+))a*b\1/, "baaabac", "3:aba,a"],
  [/(.*?)a(?!(a+)b\2c)\2(.*)/, "baaabaac", "0:baaabaac,ba,,abaac"],
  [/(?<=(\d+)(\d+))$/, "1053", "4:,1,053"],
  [/(?<!b*)a|(?<=a*?)b/, "aab", "2:b"],
  [/(?:a*?)*?b/, "aaab", "0:aaab"],
  [/^(?:(\w+)=(\d{1,3});)+$/, "ab=1;c=22;", "0:ab=1;c=22;,c,22"],
  [/(?:foo|bar|baz)+qux/i, "xFOObazQUX", "1:FOObazQUX"],
  [/[^\s,]{2,3}?é/u, "a, bcdé", "3:bcdé"],
  [/\bx.{0,2}$/m, "ax\nx1\n", "3:x1"],
  [/(x+x+)+y/, "x".repeat(40), "no"],
  [/(?:a|a)*(?:a|a)*c/, "a".repeat(200), "no"],
  [/(?:a|a)*?(?:ab?|a)+(?:a|a)*c/, "a".repeat(600), "no"]
];
for (const [re, text, want] of rows) {
  const m = re.exec(text), got = m ? m.index + ":" + m.join() : "no";
  if (got !== want) throw new Error(re + " gave " + got);
}
if ("a1b22".replace(/(\d)(\d)?/g, "<$1$2>") !== "a<1>b<22>") throw new Error("replace");
console.log("ok");
