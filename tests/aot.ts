import { existsSync } from "node:fs";
import * as fs from "node:fs";
import { add, noted, total, type Pair } from "./aot-parts/all.ts";
import sum from "./aot-parts/deep/sum.ts";
import { names } from "./aot-parts/deep/../seen.ts";

const pair: Pair = [2, 3];
const calls = noted("main");
const got = [add(pair), total([1, 2, 3]), sum === total, names.join(), calls, existsSync("no such file"), typeof fs.readFileSync, (function (this: unknown) { return this === undefined; })()];
const want = '[5,6,true,"start,main,sum",2,false,"function",true]';
if (JSON.stringify(got) !== want) throw new Error(JSON.stringify(got) + " is not " + want);
console.log("aot ts ok");
