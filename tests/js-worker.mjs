// A worker, like a program on stdin, is started without a file.
import { Worker } from "node:worker_threads";
import { execFileSync } from "node:child_process";
const said = await new Promise((r) => new Worker('require("worker_threads").parentPort.postMessage(6 * 7)', { eval: true }).on("message", r));
if (said === 42 && String(execFileSync(process.execPath, { input: "console.log(6 * 7)" })) === "42\n") console.log("js worker ok");
