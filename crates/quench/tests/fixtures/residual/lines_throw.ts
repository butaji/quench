import { createInterface } from "node:readline";

async function main(): Promise<void> {
  for await (const line of createInterface({ input: process.stdin })) {
    if (line.length === 0) throw new Error("empty line");
  }
}

main();
