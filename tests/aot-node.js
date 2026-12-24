const readline = require("node:readline"), { EventEmitter } = require("events");
const args = process.argv.slice(2), rl = readline.createInterface({ input: process.stdin, output: process.stdout, prompt: "> " }), said = new EventEmitter();
said.on("line", (line) => console.log(line.toUpperCase(), args.join()));
rl.on("line", (line) => { if (line === "quit") return rl.close(); said.emit("line", line); rl.prompt(); });
rl.on("close", () => { console.log(require.main === module && (1234.5).toLocaleString("de-DE") === "1.234,5" ? "aot node ok" : "wrong"); process.exitCode = 3; });
rl.prompt();
