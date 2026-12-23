let writes = 0;
Object.defineProperty(ReferenceError.prototype, "message", {
  set(value) { ++writes; }, configurable: true
});

function missing() {
  try { return undeclaredBinding; }
  catch (error) { return error; }
}

const first = missing();
const second = missing();
const d = Object.getOwnPropertyDescriptor(first, "message");
if (!(first instanceof ReferenceError) || first === second || writes !== 0 ||
    typeof d.value !== "string" || !d.value.includes("undeclaredBinding") ||
    !d.writable || d.enumerable || !d.configurable)
  throw new Error("invalid ReferenceError message");

first.message = "changed";
if (first.message !== "changed" || second.message !== d.value ||
    !delete first.message || Object.hasOwn(first, "message"))
  throw new Error("shared error state");
console.log("ok");
