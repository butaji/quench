import http, { createServer } from "node:http";
if (http.createServer !== createServer) throw new Error("two modules");
import { readFileSync } from "node:fs";
import process, { env } from "node:process";
if (process.env !== env || typeof env.PATH !== "string" || "GONE" in env) throw new Error("the environment");
const text = readFileSync("tests/js-http.mjs", "utf8"), bytes = readFileSync("tests/js-http.mjs");
if (!text.startsWith("import http") || !(bytes instanceof Uint8Array) || bytes.length !== text.length) throw new Error("the file");
try { readFileSync("no/such/file"); throw new Error("read nothing"); } catch (e) { if (e.code !== "ENOENT") throw e; }
const s = createServer((q, r) => { r.end(); }); s.listen(0, () => s.close(() => console.log("js http module ok")));
