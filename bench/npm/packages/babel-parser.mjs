import {parse} from "@babel/parser";
let code = ""; for (let i = 0; i < 40; i++) code += `export async function f${i}({a, b = ${i}}, ...rest) { for (const x of rest) { if (x?.y ?? a) await b(\`t\${x}\`); } return class K${i} extends a { #p = /r+/g; get v() { return this.#p; } }; }\n`;
export default () => { const ast = parse(code, {sourceType: "module"}); return ast.program.body.length * 100000 + ast.end; };
