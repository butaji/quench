// A program that names something only Node has starts on trial in the small image. What it writes is seen when it writes it, and once.
const { spawn } = require("node:child_process"), fs = require("node:fs"), os = require("node:os"), path = require("node:path");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "early-"));
const wait = "function work(n) { let s = 0; for (let i = 0; i < n; i++) s = (s + i) % 1000003; return s; }\n" +
  "function until(ms) { const end = Date.now() + ms; let s = 0; while (Date.now() < end) s += work(100); return s; }\n";
const programs = {
  hot: wait + "until(50); print('first'); until(600); print('last'); function later() { return structuredClone({}); }",
  cold: "print('first'); const end = Date.now() + 40; while (Date.now() < end); print('next'); const e2 = Date.now() + 600; while (Date.now() < e2);\n" +
    "print('last'); function later() { return structuredClone({}); }",
};
let left = 4;
for (const [name, text] of Object.entries(programs)) {
  const file = path.join(dir, name + ".js");
  fs.writeFileSync(file, text.replaceAll("print(", "console.log("));
  for (const mode of [[], ["--no-jit"]]) {
    const child = spawn(process.execPath, [...mode, file]);
    let said = "", seen = 0;
    child.stdout.on("data", (d) => { said += d; if (!seen) seen = Date.now(); });
    child.on("close", (code) => {
      const early = Date.now() - seen, lines = name === "hot" ? "first\nlast\n" : "first\nnext\nlast\n";
      if (code !== 0 || said !== lines) throw new Error(`${name} ${mode}: ${code} ${JSON.stringify(said)}`);
      if (early < 300) throw new Error(`${name} ${mode}: its first line came ${early} ms before its end`);
      if (--left === 0) { fs.rmSync(dir, { recursive: true }); console.log("js shown early ok"); }
    });
  }
}
