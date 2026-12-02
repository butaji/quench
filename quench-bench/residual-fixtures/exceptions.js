// try/catch without run-time checks: a throw resumes at the nearest handler through the call sites' records (zero
// cost where nothing throws), a catch may rethrow to its caller's handler, a null object's field read under a
// protected call raises the TypeError, and an error's message is built from the pieces of a concatenation.
function Task(id, next) { this.id = id; this.next = next; }
function check(value, limit) {
  if (value > limit) throw new RangeError("value " + value + " over " + limit);
  return value;
}
function sum(n, limit) {
  var total = 0;
  for (var i = 0; i < n; i = (i + 1) | 0) total = (total + check(i, limit)) | 0;
  return total;
}
function guarded(n, limit) {
  try { return sum(n, limit); } catch (e) { return -1; }
}
function relay(n, limit) {
  try { return sum(n, limit); } catch (e) { throw new Error("relayed"); }
}
function outer(n, limit) {
  try { return relay(n, limit); } catch (e) { return -2; }
}
function walk(task) {
  var count = 0;
  while (true) { task = task.next; count = (count + 1) | 0; if (count > 100) break; }
  return count;
}
function safeWalk(task) {
  try { return walk(task); } catch (e) { return 7; }
}
const n = +process.argv[process.argv.length - 1];
const chain = new Task(1, new Task(2, null));
function label(task) { console.log("task " + task.id + " of " + safeWalk(task) + "!"); }
label(chain);
console.log("exceptions", guarded(n, 100), guarded(n, 3), outer(n, 100), outer(n, 3), safeWalk(chain));
