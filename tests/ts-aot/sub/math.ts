import { area } from "../shapes.ts";
export const total = (xs: { w: number; h: number }[]): number => xs.reduce((s, x) => s + area(x), 0);
export enum Unit { Mm = "mm", Cm = "cm" }
export default (x: number) => x * 2;
(globalThis as { loads?: string }).loads = ((globalThis as { loads?: string }).loads ?? "") + "math ";
