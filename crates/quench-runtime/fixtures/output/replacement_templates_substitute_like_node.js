// GetSubstitution: `$$`, `$&`, `` $` ``, `$'`, `$n`/`$nn` within the capture count, `$<name>`
// with named groups, and every other `$` (trailing, before a non-digit, an absent group)
// kept as text, through `replace` and `replaceAll`.
for (const [s, pat, rep] of [["a-b-c", "-", "+"], ["a-b-c", /-/g, "++"], ["abc", "b", "$&$&"], ["abc", "b", "x$$y$"], ["abc", /(b)/, "[$1$2$`$']"], ["abc", "b", "$"], ["abc", "b", ""], ["aXbXc", /x/gi, "é$"], ["abc", /(?<n>b)/, "<$<n>>$<m>x$"], ["abc", "z", "q"], ["a.b", ".", "$'$`"], ["abcabc", /b/g, "12$345"], ["abab", "b", "$`|$'|$&"], ["aaa", "a", "$$$"], ["abc", /(a)(b)(c)/, "$3$2$1$0$4$03$10"], ["xyx", "x", "-$-$a-"]]) print(s.replace(pat, rep) + " " + (typeof pat === "string" ? s.replaceAll(pat, rep) : "-"));
// expect: a+b-c a+b+c
// expect: a++b++c -
// expect: abbc abbc
// expect: ax$y$c ax$y$c
// expect: a[b$2ac]c -
// expect: a$c a$c
// expect: ac ac
// expect: aé$bé$c -
// expect: a<b>x$c -
// expect: abc abc
// expect: abab abab
// expect: a12$345ca12$345c -
// expect: aa|ab|bab aa|ab|baaba||b
// expect: $$aa $$$$$$
// expect: cba$0$4ca0 -
// expect: -$-$a-yx -$-$a-y-$-$a-
