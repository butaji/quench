// A worker, like a program on stdin, is started without a file.
import { Worker } from "node:worker_threads";
import { execFileSync, spawn } from "node:child_process";
const said = await new Promise((r) => new Worker('require("worker_threads").parentPort.postMessage(6 * 7)', { eval: true }).on("message", r));
if (said === 42 && String(execFileSync(process.execPath, { input: "console.log(6 * 7)" })) === "42\n") console.log("js worker ok");
// The workers that compile are copies of the process: they hold none of its files, so a closed pipe is closed for its reader.
const child = spawn("cat", { stdio: ["pipe", "ignore", "ignore"] }), kept = [];
for (let i = 0; i < 6e5; i++) kept.push({ i, s: `${i}` });
const late = setTimeout(() => child.kill(), 5000);
child.on("close", (code) => { clearTimeout(late); if (code === 0 && kept.length === 6e5) console.log("js pipe ok"); });
child.stdin.destroy();
