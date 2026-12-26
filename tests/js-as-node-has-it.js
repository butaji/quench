// A file that Node starts is a module of Node: exports, module and this are there at its top, and its variables are its own.
const { execFileSync } = require("node:child_process"), fs = require("node:fs"), os = require("node:os"), path = require("node:path");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "as-node-"));
const umd = '(function(g,f){typeof exports === "object" && typeof module !== "undefined" ? f(exports) : f(g.TT={})})(this,function(e){e.a=1});';
const programs = [
  [umd + "console.log(typeof TT)", "undefined"],
  ['(function(r,f){ if (typeof define==="function"&&define.amd) define([],f); else if (typeof exports==="object") module.exports=f(); ' +
    "else r.Lib=f(); }(this,function(){return 7})); console.log(typeof Lib)", "undefined"],
  ["this.zed = 1; console.log(typeof zed)", "undefined"],
  ["const f = () => { this.zed = 1; }; f(); console.log(typeof zed)", "undefined"],
  ['if (typeof module !== "undefined" && module.exports) console.log("cjs"); else console.log("script")', "cjs"],
  ['if (typeof exports !== "undefined") console.log("has"); else console.log("not")', "has"],
  ['let q = typeof exports == "undefined" ? "u" : "d"; console.log(q)', "d"],
  ['var M = {}; if (typeof module != "undefined") M = module; console.log(Object.keys(M).length > 2)', "true"],
  ["var module = module || {}; console.log(typeof module.exports)", "object"],
  ["var top1 = 1; console.log(typeof globalThis.top1)", "undefined"],
  ['var top2 = 1; const k = "top" + 2; console.log(typeof globalThis[k])', "undefined"],
  ['if (typeof window === "undefined" && typeof define === "undefined") console.log("plain")', "plain"],
];
for (const [text, want] of programs) {
  const file = path.join(dir, "p.js");
  fs.writeFileSync(file, text);
  const said = String(execFileSync(process.execPath, [file])).trim();
  if (said !== want) throw new Error(`${text}: ${said}, not ${want}`);
}
fs.rmSync(dir, { recursive: true });
console.log("js as node has it ok");
