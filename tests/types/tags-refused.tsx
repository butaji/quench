/** @jsxImportSource ./rt */
import type { Element, Node } from "./rt/jsx-runtime.ts";
function Item({ name, children }: { name: string; children?: Node }): Element { return <li title={name}>{children}</li>; }
console.log(<Item name={1} />); // refused
console.log(<Item />); // refused
console.log(<Item name="a">{() => 1}</Item>); // refused
const s_5: string = <Item name="a" />; console.log(s_5); // refused
console.log(<Missing />); // refused
console.log(<p key={1}>x</p>); // refused
const f = (x: { a: number }): number => x.a; console.log(<f.Item />, f); // refused
const Bad = (p: { a: number }): number => p.a; console.log(<Bad a={1} />); // refused
console.log(<Item name="a" name={2} />); // refused
