import { createInterface } from "node:readline";

async function main(): Promise<void> {
  const kept: string[] = [];
  for await (const line of createInterface({ input: process.stdin })) {
    kept.push(line);
  }
  console.log(`kept=${kept.length}`);
}

main();
