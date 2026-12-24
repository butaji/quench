// Exercise both operand orders through a single dynamic arithmetic site.
function check(ok) { if (!ok) throw new Error("incorrect arithmetic dispatch"); }
function pair(a, b, sum, diff, product, ratio, less) {
    check(Object.is(a + b, sum));
    check(Object.is(a - b, diff));
    check(Object.is(a * b, product));
    check(Object.is(a / b, ratio));
    check((a < b) === less);
}
pair(2, 4, 6, -2, 8, .5, true);
pair(2, .5, 2.5, 1.5, 1, 4, false);
pair(.5, 2, 2.5, -1.5, 1, .25, true);
pair(.5, .25, .75, .25, .125, 2, false);
pair(-0, 2, 2, -2, -0, -0, true);
pair(NaN, 2, NaN, NaN, NaN, NaN, false);
pair("2", .5, "20.5", 1.5, 1, 4, false);
pair(2, "4", "24", -2, 8, .5, true);
pair(2n, 4n, 6n, -2n, 8n, 0n, true);
let trace = "";
function value(label) { return {valueOf() { trace += label; return .5; }}; }
check(value("a") + value("b") === 1 && trace === "ab");
let threw = false;
try { value("c") + 1n; } catch (e) { threw = e instanceof TypeError; }
check(threw && trace === "abc");
function operand(label, n) { return {valueOf() { trace += label; return n; }}; }
check(operand("d", 3) > operand("e", 2) && trace === "abcde");
check(operand("f", 2) <= operand("g", 3) && trace === "abcdefg");
check(!(operand("h", NaN) >= operand("i", 3)) && trace === "abcdefghi");
check("a" + "b" === "ab");
check(operand("j", "s") + operand("k", 1n) === "s1" && trace === "abcdefghijk");
check(operand("l", 2) + operand("m", "s") === "2s" && trace === "abcdefghijklm");
function relations(a, b, lt, le, gt, ge) {
    check((a < b) === lt);
    check((a <= b) === le);
    check((a > b) === gt);
    check((a >= b) === ge);
}
relations(NaN, .5, false, false, false, false);
relations(.5, NaN, false, false, false, false);
relations(-0, 0, false, true, false, true);
relations("12", "2", true, true, false, false);
relations("2", "2", false, true, false, true);
relations(2n, "2", false, true, false, true);
relations("2.5", 2n, false, false, false, false);
relations(2n, NaN, false, false, false, false);
relations(2.5, 2n, false, false, true, true);
relations(2n, Infinity, true, true, false, false);
trace = "";
relations(operand("L", 2), operand("R", 2), false, true, false, true);
check(trace === "LRLRLRLR");
function branch(x, y) {
    if (x < y) return "less";
    return x === y ? "same" : "other";
}
check(branch("12", "2") === "less");
check(branch(2, 2) === "same");
check(branch(NaN, NaN) === "other");
function fallback(x) { return x ? 1 : 0; }
check(fallback("") === 0 && fallback([]) === 1 && fallback(NaN) === 0);
