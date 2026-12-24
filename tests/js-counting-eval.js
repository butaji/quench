// A direct eval can rewrite the names it sees, so functions near one stay ordinary.
function check(ok, what) { if (!ok) throw new Error("counting functions: " + what); }
function local() {
  function a(n) { return n < 1 ? 0 : a(n - 1) + 1; }
  const before = a(3); eval("a = () => 40"); return before + a(3);
}
check(local() === 43, "eval nearby");
const later = (n) => n < 1 ? 1 : later(n - 1) * n;
let put = ""; try { eval("later = 1"); } catch (e) { put = e.name; }
check(put === "TypeError" && later(3) === 6, "a const stays: " + put);
console.log("counting functions near eval ok");
