// Every tag here holds, and the program prints what the TypeScript compiler's output prints: tests/types/tags.expected
/** @jsxImportSource ./rt */
import type { Element } from "./rt/jsx-runtime.ts";
const El = { a: { B: (p: { readonly x?: number }): Element => <i>{p.x}</i> } };
const a = 5, i = 1;
const cmp = a < 3 || a > i;
const T = (p: { readonly render: (n: number) => Element }): Element => p.render(3);
const all = [
  <El.a.B x={a / 2} />, <T render={(n) => <b>{n > 2 ? <i>big</i> : "small"}</b>} />,
  <p>
    one
    two   three
    <br/> four{" "}
    {`t${a}`} / {"a>b"} it's "fine" // not a comment
  </p>,
  <p title="a &lt; b &quot;q&quot;" alt='&#x1F600;' /* c */ x // d
    y={"z"} on:click="n" />,
  <a>&#0065;&hearts;&unknown;& &amp;amp;</a>, <a b=<i/> />, <></>,
];
class C { r(): Element { return <p>{this.v}<></></p>; } v = 2; }
async function g(): Promise<Element> { return <p>{await Promise.resolve(1)}</p>; }
import type { Node } from "./rt/jsx-runtime.ts";
function Item({ name, children }: { name: string; children?: Node }): Element { return <li title={name}>{children}</li>; }
const page = (
  <main key="k" class="x &amp; y" data-n={1 + 1} aria-label='it"s
two' hidden>
    Hello,   world &copy; &nope; é
    {/* nothing */}
    {["a", "b"].map((n) => <Item name={n} key={n}>{n}{" "}!</Item>)}
    <><b>1</b>{2 > 1 && <i/>}</>
    <my-tag a:b="c"></my-tag  > tail
  </main>
);
console.log(cmp);
for (const e of all) console.log(JSON.stringify(e.props));
console.log(JSON.stringify(page.props), page.key);
g().then((e) => { console.log(JSON.stringify(e.props), JSON.stringify(new C().r().props)); });
