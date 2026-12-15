// forms: Specialized
// prelude: super_chain
 const strs = ["a,b,c", "", "a, b, c", "x\r\ny\r\nz", "😀,😁", "a--b--", "--", "é, è"]; const seps = [",", ", ", "--", "\r\n", "", undefined, /,/, /\s*,\s*/, "\ud83d"]; const parts = []; for (const s of strs) for (const sep of seps) for (const lim of [undefined, 0, 2]) parts.push(JSON.stringify(s.split(sep, lim))); const long = "ab, ".repeat(500) + "end"; parts.push(long.split(", ").length + " " + long.split(", ", 3).join("|")); const text = parts.join("\n"); let h = 7; for (let i = 0; i < text.length; i++) h = (h * 31 + text.charCodeAt(i)) % 1000000007; print([h, parts.length, parts[7], parts[parts.length - 1]].join(" ")); 
// expect: 430364895 217 [] 501 ab|ab|ab
