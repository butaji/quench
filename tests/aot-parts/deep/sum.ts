import { seen } from "../seen.ts";
export type Pair = readonly [number, number];
export const add = ([a, b]: Pair): number => a + b;
export default function (xs: readonly number[]): number {
  seen("sum");
  let s = 0;
  for (const x of xs) s = add([s, x]);
  return s;
}
