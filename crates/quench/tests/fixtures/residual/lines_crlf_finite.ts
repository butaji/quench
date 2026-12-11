import { createInterface } from "node:readline";

const CRLF_DELAY_MS = 100;

async function main(): Promise<void> {
  let count = 0;
  for await (const line of createInterface({ input: process.stdin, crlfDelay: CRLF_DELAY_MS })) {
    count += line.length;
  }
  console.log(`count=${count}`);
}

main();
