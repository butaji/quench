//! Language subset tests: regexp matching.

use super::*;

/// `@@split` converts an object limit after constructing its splitter, which observes a
/// prototype `exec` the conversion installs.
#[test]
fn regexp_split_observes_exec_replaced_by_its_limit() {
    assert_eq!(
        output(
            "const r = /a/[Symbol.split]('abba', { valueOf() { RegExp.prototype.exec = () => null; return 100; } }); print(r.length);"
        ),
        ["1"]
    );
}

#[test]
fn regexp_tests_through_a_proved_builtin_exec_keep_exec_lookups() {
    // `test` calls the builtin exec in place while a proof for the RegExp's shape names the
    // prototype's `exec` slot (`RegExpExecProof`): a patched, restored, own, deleted and
    // accessor `exec`, a RegExp with another prototype and a prototype without `exec`.
    // Node 26 prints the same.
    let source = r#"
(function () {
const out = [];
const re = /b/y;
function run(r, s) { let n = 0; for (let i = 0; i < 200; i++) { r.lastIndex = 1; if (r.test(s)) n++; } return n; }
out.push(run(re, "abc"));
const proto = RegExp.prototype, exec = proto.exec;
let calls = 0;
proto.exec = function (s) { calls++; return exec.call(this, s); };
out.push(run(re, "abc"), calls);
proto.exec = exec; calls = 0;
out.push(run(re, "abc"), calls);
const own = /b/y; own.exec = function () { calls++; return null; };
out.push(run(own, "abc"), calls); calls = 0;
delete own.exec; out.push(run(own, "abc"));
Object.defineProperty(proto, "exec", { get() { calls++; return exec; }, configurable: true });
out.push(run(re, "abc"), calls);
Object.defineProperty(proto, "exec", { value: exec, writable: true, configurable: true }); calls = 0;
out.push(run(re, "abc"));
const sub = /b/y; Object.setPrototypeOf(sub, Object.create(proto, { exec: { value() { calls++; return {}; } } }));
out.push(run(sub, "abc"), calls); calls = 0;
delete proto.exec;
let threw = ""; try { run(/b/y, "abc"); } catch (e) { threw = e.constructor.name; } out.push(threw);
proto.exec = exec;
out.push(run(/b/y, "abc"), run(/c/y, "abc"));
print(out.join(" "));
})();
"#;
    assert_eq!(
        output(source),
        ["200 200 200 200 0 0 200 200 200 200 200 200 200  200 0"]
    );
}

/// The `source` text of `sticky_searches_their_start_set_excludes_keep_their_matches`.
const STICKY_SEARCHES_THEIR_START_SET_EXCLUDES_KEEP_THEIR_MATCHES_SOURCE: &str = r#"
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
"#;

#[test]
fn sticky_searches_their_start_set_excludes_keep_their_matches() {
    // A sticky search whose one position admits no match start is refused before the
    // subject is prepared (`Regex::excludes_search`): starts in and past the subject, the
    // subject's start and end edges, multiline and caseless patterns, non-ASCII and astral
    // units, empty matches, lookbehind and a global sticky regexp. Node 26 prints the same.
    let source = STICKY_SEARCHES_THEIR_START_SET_EXCLUDES_KEEP_THEIR_MATCHES_SOURCE;
    assert_eq!(
        output(source),
        [
            "-0f0 -0f0 2abc5t5 -0f0 6def9t9 -0f0 -0f0 0a1t1 1b2t2 -0f0 -0f0 4b5t5 -0f0 0a1t1 -0f0 2a3t3 3b4t4 -0f0 -0f0 -0f0 33t3 -0f0 1q2t2 22t2 0ét2t2 -0f0 2ét4t4 0a1t1 1😀x4t4 -0f0 -0f0 1é2t2 2b3t3 -0f0 00t0 11t1 22t2 -0f0 -0f0 1a2t2 -0f0 -0f0 2foo5t5 -0f0 1b2t2 0 12t2 112t2 -0f0 324t4 "
        ]
    );
}

/// The `source` text of `unicode_regexp_last_index_inside_a_surrogate_pair_starts_at_its_lead`.
const UNICODE_REGEXP_LAST_INDEX_INSIDE_A_SURROGATE_PAIR_STARTS_AT_ITS_LEAD_SOURCE: &str = r#"
    (function () {
      const s = "a\u{1F600}x";
      const out = [];
      const show = (label, re, m) => out.push(label + ":" + (m ? m.index + "|" + JSON.stringify(Array.from(m)) : "null") + "|li=" + re.lastIndex);
      for (const [src, flags] of [["\\u{1F600}x|a", "uy"], ["\\u{1F600}x", "gu"], ["\\u{1F600}x", "uy"], ["(\\u{1F600})(x)", "guy"], ["x", "uy"], ["x", "gu"], ["\\u{1F600}x", "y"], ["\\u{1F600}x", "g"], ["[^a]", "uy"], [".", "uy"], ["", "uy"], ["", "gu"], ["(?:)", "y"], ["\\udc00x", "uy"], ["\\udc00", "u"], ["\\ude00x", "y"]]) {
        for (const li of [1, 2, 3, 4]) {
          const re = new RegExp(src, flags); re.lastIndex = li;
          show("exec /" + src + "/" + flags + " @" + li, re, re.exec(s));
          const re2 = new RegExp(src, flags); re2.lastIndex = li;
          out.push("test:" + re2.test(s) + "|li=" + re2.lastIndex);
        }
      }
      for (let i = 0; i < 3; i++) {
        const re = /\u{1F600}x/uy; re.lastIndex = 2;
        const r = re.exec(s); out.push("loop:" + (r && r.index) + "|" + re.lastIndex);
      }
      let re = /\u{1F600}x|a/uy; re.lastIndex = 2;
      out.push("match:" + JSON.stringify(s.match(re)) + "|li=" + re.lastIndex);
      re = /\u{1F600}x/uy; re.lastIndex = 2;
      out.push("replace:" + JSON.stringify(s.replace(re, "[$&]")) + "|li=" + re.lastIndex);
      re = /\u{1F600}x/uy; re.lastIndex = 2;
      out.push("replaceFn:" + JSON.stringify(s.replace(re, (m, i) => "<" + m + "@" + i + ">")) + "|li=" + re.lastIndex);
      re = /\u{1F600}x/guy; re.lastIndex = 2;
      out.push("replaceG:" + JSON.stringify(s.replace(re, "[$&]")) + "|li=" + re.lastIndex);
      re = /\u{1F600}x/uy; re.lastIndex = 2;
      out.push("search:" + s.search(re) + "|li=" + re.lastIndex);
      re = /x/uy; re.lastIndex = 2;
      out.push("split:" + JSON.stringify(s.split(re)) + "|li=" + re.lastIndex);
      re = /(?:)/uy;
      out.push("splitEmpty:" + JSON.stringify(s.split(re).map(p => p.length)));
      re = /\u{1F600}x/uy; re.lastIndex = 2;
      out.push("matchAll:" + JSON.stringify([..."a\u{1F600}x\u{1F600}x".matchAll(new RegExp(re.source, "guy"))].map(m => m.index)));
      re = /\u{1F600}x/gu; re.lastIndex = 2;
      out.push("matchAllLI:" + JSON.stringify([...s.matchAll(re)].map(m => m.index)));
      for (const line of out) console.log(line);
    })();
"#;

/// The expected `exec`, `test` and string-method results of the surrogate-pair `lastIndex`
/// program, one per line.
const UNICODE_LAST_INDEX_EXPECTED: &str = r#"
        exec /\u{1F600}x|a/uy @1:1|["😀x"]|li=4
        test:true|li=4
        exec /\u{1F600}x|a/uy @2:1|["😀x"]|li=4
        test:true|li=4
        exec /\u{1F600}x|a/uy @3:null|li=0
        test:false|li=0
        exec /\u{1F600}x|a/uy @4:null|li=0
        test:false|li=0
        exec /\u{1F600}x/gu @1:1|["😀x"]|li=4
        test:true|li=4
        exec /\u{1F600}x/gu @2:1|["😀x"]|li=4
        test:true|li=4
        exec /\u{1F600}x/gu @3:null|li=0
        test:false|li=0
        exec /\u{1F600}x/gu @4:null|li=0
        test:false|li=0
        exec /\u{1F600}x/uy @1:1|["😀x"]|li=4
        test:true|li=4
        exec /\u{1F600}x/uy @2:1|["😀x"]|li=4
        test:true|li=4
        exec /\u{1F600}x/uy @3:null|li=0
        test:false|li=0
        exec /\u{1F600}x/uy @4:null|li=0
        test:false|li=0
        exec /(\u{1F600})(x)/guy @1:1|["😀x","😀","x"]|li=4
        test:true|li=4
        exec /(\u{1F600})(x)/guy @2:1|["😀x","😀","x"]|li=4
        test:true|li=4
        exec /(\u{1F600})(x)/guy @3:null|li=0
        test:false|li=0
        exec /(\u{1F600})(x)/guy @4:null|li=0
        test:false|li=0
        exec /x/uy @1:null|li=0
        test:false|li=0
        exec /x/uy @2:null|li=0
        test:false|li=0
        exec /x/uy @3:3|["x"]|li=4
        test:true|li=4
        exec /x/uy @4:null|li=0
        test:false|li=0
        exec /x/gu @1:3|["x"]|li=4
        test:true|li=4
        exec /x/gu @2:3|["x"]|li=4
        test:true|li=4
        exec /x/gu @3:3|["x"]|li=4
        test:true|li=4
        exec /x/gu @4:null|li=0
        test:false|li=0
        exec /\u{1F600}x/y @1:null|li=0
        test:false|li=0
        exec /\u{1F600}x/y @2:null|li=0
        test:false|li=0
        exec /\u{1F600}x/y @3:null|li=0
        test:false|li=0
        exec /\u{1F600}x/y @4:null|li=0
        test:false|li=0
        exec /\u{1F600}x/g @1:null|li=0
        test:false|li=0
        exec /\u{1F600}x/g @2:null|li=0
        test:false|li=0
        exec /\u{1F600}x/g @3:null|li=0
        test:false|li=0
        exec /\u{1F600}x/g @4:null|li=0
        test:false|li=0
        exec /[^a]/uy @1:1|["😀"]|li=3
        test:true|li=3
        exec /[^a]/uy @2:1|["😀"]|li=3
        test:true|li=3
        exec /[^a]/uy @3:3|["x"]|li=4
        test:true|li=4
        exec /[^a]/uy @4:null|li=0
        test:false|li=0
        exec /./uy @1:1|["😀"]|li=3
        test:true|li=3
        exec /./uy @2:1|["😀"]|li=3
        test:true|li=3
        exec /./uy @3:3|["x"]|li=4
        test:true|li=4
        exec /./uy @4:null|li=0
        test:false|li=0
        exec //uy @1:1|[""]|li=1
        test:true|li=1
        exec //uy @2:1|[""]|li=1
        test:true|li=1
        exec //uy @3:3|[""]|li=3
        test:true|li=3
        exec //uy @4:4|[""]|li=4
        test:true|li=4
        exec //gu @1:1|[""]|li=1
        test:true|li=1
        exec //gu @2:1|[""]|li=1
        test:true|li=1
        exec //gu @3:3|[""]|li=3
        test:true|li=3
        exec //gu @4:4|[""]|li=4
        test:true|li=4
        exec /(?:)/y @1:1|[""]|li=1
        test:true|li=1
        exec /(?:)/y @2:2|[""]|li=2
        test:true|li=2
        exec /(?:)/y @3:3|[""]|li=3
        test:true|li=3
        exec /(?:)/y @4:4|[""]|li=4
        test:true|li=4
        exec /\udc00x/uy @1:null|li=0
        test:false|li=0
        exec /\udc00x/uy @2:null|li=0
        test:false|li=0
        exec /\udc00x/uy @3:null|li=0
        test:false|li=0
        exec /\udc00x/uy @4:null|li=0
        test:false|li=0
        exec /\udc00/u @1:null|li=1
        test:false|li=1
        exec /\udc00/u @2:null|li=2
        test:false|li=2
        exec /\udc00/u @3:null|li=3
        test:false|li=3
        exec /\udc00/u @4:null|li=4
        test:false|li=4
        exec /\ude00x/y @1:null|li=0
        test:false|li=0
        exec /\ude00x/y @2:2|["\ude00x"]|li=4
        test:true|li=4
        exec /\ude00x/y @3:null|li=0
        test:false|li=0
        exec /\ude00x/y @4:null|li=0
        test:false|li=0
        loop:1|4
        loop:1|4
        loop:1|4
        match:["😀x"]|li=4
        replace:"a[😀x]"|li=4
        replaceFn:"a<😀x@1>"|li=4
        replaceG:"a😀x"|li=0
        search:-1|li=2
        split:["a😀",""]|li=2
        splitEmpty:[1,2,1]
        matchAll:[]
        matchAllLI:[1]
"#;

#[test]
fn unicode_regexp_last_index_inside_a_surrogate_pair_starts_at_its_lead() {
    // RegExpBuiltinExec reads a Unicode-mode `lastIndex` inside a surrogate pair as the
    // index of the code point holding it, the pair's lead: a sticky match may start there,
    // and a global search starts there rather than past the pair (Node's results).
    let source = UNICODE_REGEXP_LAST_INDEX_INSIDE_A_SURROGATE_PAIR_STARTS_AT_ITS_LEAD_SOURCE;
    let expected = UNICODE_LAST_INDEX_EXPECTED
        .trim()
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>();
    assert_eq!(output(source), expected);
}
