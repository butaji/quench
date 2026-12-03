import { createInterface } from "node:readline";

async function main(): Promise<void> {
  let count = 0;
  for await (const line of createInterface({ input: process.stdin })) {
    count += line.length;
  }
  console.log(`count=${count}`);
}

main();
