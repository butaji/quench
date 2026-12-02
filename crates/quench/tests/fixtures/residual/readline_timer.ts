import { createInterface } from "node:readline";

const TICK_MS = 1000;

// A timer pending beside standard input: an await may resume after the timer's callback runs.
setTimeout(() => console.log("tick"), TICK_MS);

async function main(): Promise<void> {
  const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
  let count = 0;
  for await (const line of rl) {
    count += line.length;
  }
  console.log(`count=${count}`);
}

main();
