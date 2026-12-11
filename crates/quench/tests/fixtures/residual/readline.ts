import { createInterface } from "node:readline";

interface Totals {
  lines: number;
  words: number;
  numbers: number;
  sum: number;
}

const SPACE = 32;
const DIGIT_ZERO = 48;
const DIGIT_NINE = 57;
const DECIMAL_BASE = 10;

function tally(totals: Totals, line: string): void {
  totals.lines++;
  const length = line.length;
  let index = 0;
  while (index < length) {
    while (index < length && line.charCodeAt(index) === SPACE) index++;
    if (index >= length) break;
    totals.words++;
    let value = 0;
    let digits = true;
    while (index < length && line.charCodeAt(index) !== SPACE) {
      const code = line.charCodeAt(index);
      if (code >= DIGIT_ZERO && code <= DIGIT_NINE) {
        value = value * DECIMAL_BASE + (code - DIGIT_ZERO);
      } else {
        digits = false;
      }
      index++;
    }
    if (digits) {
      totals.numbers++;
      totals.sum += value;
    }
  }
}

async function main(): Promise<void> {
  const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
  const totals: Totals = { lines: 0, words: 0, numbers: 0, sum: 0 };
  for await (const line of rl) {
    tally(totals, line);
  }
  console.log(
    `lines=${totals.lines} words=${totals.words} numbers=${totals.numbers} sum=${totals.sum}`,
  );
}

main();
