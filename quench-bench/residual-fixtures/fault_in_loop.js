// A null read faults in a looping callee that keeps no frame record; its caller's handler catches it (unwind spans).
function Task(id, next) { this.id = id; this.next = next; }
function walk(task) { while (true) { task = task.next; } }
function safeWalk(task) { try { return walk(task); } catch (e) { return 7; } }
console.log("fault_in_loop " + safeWalk(new Task(1, new Task(2, null))));
