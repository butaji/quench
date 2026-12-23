import MagicString from "magic-string";
const src = "const answer = compute(value, other);\n".repeat(100);
export default () => {
    const s = new MagicString(src);
    for (let i = 0; i < 100; i++) { s.overwrite(i * 38 + 6, i * 38 + 12, "result" + i); s.appendLeft(i * 38 + 15, "/*x*/"); }
    return s.toString().length + s.generateMap({hires: true}).mappings.length * 10000;
};
