// forms: Specialized
// A sticky search whose one position admits no match start is refused before the
// subject is prepared (`Regex::excludes_search`): starts in and past the subject, the
// subject's start and end edges, multiline and caseless patterns, non-ASCII and astral
// units, empty matches, lookbehind and a global sticky regexp. Node 26 prints the same.

(function () {
const cases = [
  [/[a-z]+/y, "12abc def", [0, 1, 2, 5, 6, 9, 10]],
  [/^a|b/y, "ab ab", [0, 1, 2, 3, 4, 5]],
  [/^a|b/my, "a\nab", [0, 1, 2, 3, 4]],
  [/x*$/y, "abc", [0, 2, 3]],
  [/$|q/y, "aq", [0, 1, 2]],
  [/ét/y, "étét", [0, 1, 2]],
  [/\u{1F600}x|a/uy, "a\u{1F600}x", [0, 1, 3]],
  [/[^a]/y, "aéb", [0, 1, 2, 3]],
  [/(?:)/y, "ab", [0, 1, 2, 3]],
  [/A/iy, "xa", [0, 1, 2]],
  [/\bfoo/y, "a foo", [0, 2]],
  [/(?<=a)b/y, "ab", [0, 1]],
  [/\s*\d/gy, " 1x2", [0, 1, 2, 3]],
];
const rounds = [];
for (let round = 0; round < 300; round++) {
  let line = "";
  for (const [re, s, starts] of cases) {
    for (const at of starts) {
      re.lastIndex = at;
      const m = re.exec(s);
      line += (m ? m.index + m[0] : "-") + re.lastIndex;
      re.lastIndex = at;
      line += (re.test(s) ? "t" : "f") + re.lastIndex + " ";
    }
  }
  rounds.push(line);
}
print(rounds[0] === rounds[299] ? rounds[0] : "unsteady");
})();
// expect: -0f0 -0f0 2abc5t5 -0f0 6def9t9 -0f0 -0f0 0a1t1 1b2t2 -0f0 -0f0 4b5t5 -0f0 0a1t1 -0f0 2a3t3 3b4t4 -0f0 -0f0 -0f0 33t3 -0f0 1q2t2 22t2 0ét2t2 -0f0 2ét4t4 0a1t1 1😀x4t4 -0f0 -0f0 1é2t2 2b3t3 -0f0 00t0 11t1 22t2 -0f0 -0f0 1a2t2 -0f0 -0f0 2foo5t5 -0f0 1b2t2 0 12t2 112t2 -0f0 324t4 
