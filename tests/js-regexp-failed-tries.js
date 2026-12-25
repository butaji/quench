// What one run noted about failed attempts must not reach the next run of the same expression.
const heavy = [/^(a+)+$/, /^(?:a|ab)*c/, /(x+x+)+y/, /^(\w+\s?)*$/, /(?:(a*)b?)*c/, /^(([a-z])+.)+[A-Z]([a-z])+$/, /(?=(a+)+b)a/, /^(?:(a+)|b)*?d/];
const texts = ["a".repeat(18) + "!", "a".repeat(18), "ab".repeat(9) + "c", "x".repeat(14), "x".repeat(14) + "y", "word ".repeat(4) + "!", "word ".repeat(4), "a".repeat(14) + "Bcd", "aab".repeat(6) + "d", "", "c"];
const show = (r, s) => { const m = r.exec(s); return m ? [m.index, m[0].length, ...m.slice(1)].join(",") : "none"; };
for (const r of heavy) { const first = texts.map((s) => show(r, s)); const back = [...texts].reverse().map((s) => show(r, s)).reverse(); const fresh = texts.map((s) => show(new RegExp(r.source, r.flags), s)); console.log(first.join("|")); if (first.join() !== back.join() || first.join() !== fresh.join()) console.log("differs", r.source); }
const deep = /^(?:(a)|b)*$/; let left = 0; const down = () => { try { deep.test("ab".repeat(400) + "!"); down(); } catch (e) { left++; } }; down(); console.log(left > 0, deep.test("ab".repeat(400)), deep.test("ab".repeat(400) + "!"), deep.test("ba"));
