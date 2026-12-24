let x = 1.0;
for (let i = 0; i < 12; ++i) x = 0.5 * (x + 2.0 / x);
if (Math.floor(x * 1000) !== 1414) throw Error("iteration");
const fixed = 3 / 2;
let tdz = false;
try { $262.evalScript("lateFloat"); } catch (e) { tdz = e instanceof ReferenceError; }
let lateFloat = 3 / 2;
if (!tdz) throw Error("TDZ");
let refused = false;
try { $262.evalScript("fixed = 8"); } catch (e) { refused = e instanceof TypeError; }
if (!refused || fixed !== 1.5) throw Error("const");
$262.evalScript("x = 2");
if (x !== 2 || x + 0.25 !== 2.25 || $262.evalScript("[3,4,5][x]") !== 5) throw Error("lexical write");
x = -0.0;
if (!Object.is(x, -0) || !Object.is($262.evalScript("x"), -0)) throw Error("negative zero");
$262.evalScript("x = 'text'");
if (x + 0.25 !== "text0.25") throw Error("dynamic");
console.log("float scope ok");
