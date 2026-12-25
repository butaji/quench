import { twice } from "esm";
import hi, { nothing } from "mixed"; // refused
import star from "star";
const s: string = twice(2); // refused
const t: string = twice("2"); // refused
const u: number = hi("x"); // refused
const v: string = star.sum; // refused
const w: string = star.default; // refused
console.log(s, t, u, v, w);
