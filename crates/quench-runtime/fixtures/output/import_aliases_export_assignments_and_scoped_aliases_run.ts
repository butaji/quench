const require = (name: string) => "got " + name;
namespace Outer { export namespace Inner { export const v = 4; } }
import mod = require("m");
import alias = Outer.Inner;
namespace Wrap { import local = Outer.Inner; export const seen = local.v + 1; }
const module: any = { exports: {} };
const value = 41;
export = value + 1;
console.log([mod, alias.v, Wrap.seen, module.exports].join(" "));
// expect: got m 4 5 42
