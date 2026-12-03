import { createInterface } from "node:readline";

async function main(): Promise<void> {
  let last = "";
  for await (const line of createInterface({ input: process.stdin })) {
    last = line;
  }
  console.log(`last=${last.length}`);
}

main();
