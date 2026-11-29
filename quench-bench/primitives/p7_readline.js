// OPS_PER_ITER=0
// The scriptc readline demo (node:readline/promises: a name question, a prompt, history, tab
// completion, echo, close) plus the completion digest its C twin prints for the same prefixes.
// Piped stdin is read all at once, so the lines after the name are buffered before the 'line'
// listener attaches and Node drops them: every engine must print the prompts and the farewell
// only. The gate feeds p7_readline.stdin.
import * as readline from "node:readline/promises";

const cmds = ["history", "exit"];
const completer = (line) => [cmds.filter((c) => c.startsWith(line)), line];
const rl = readline.createInterface({
  input: process.stdin,
  output: process.stdout,
  completer,
});

const name = await rl.question("Your name? ");
rl.setPrompt(`${name}> `);
rl.prompt();
rl.on("line", (line) => {
  if (line === "exit") return rl.close();
  if (line === "history") console.log(rl.history.join("\n"));
  else console.log(`you said: ${line}`);
  rl.prompt();
});
rl.on("close", () => {
  console.log(`bye, ${name}`);
  const probed = ["h", "hi", "e", ""]
    .map((prefix) => {
      const [hits] = completer(prefix);
      return `complete "${prefix}"=${hits.length}${hits.length ? ":" + hits.join(",") : ""}`;
    })
    .join(" ");
  console.log(probed);
});
