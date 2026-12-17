// AWFY List methods and algorithms, derived from benchmarks/Lua/list.lua.
// Copyright (c) 2016 Francois Perrad <francois.perrad@gadz.org>
// MIT license; see quench-bench/lua/awfy/list.lua.

const args = typeof process === 'undefined' ? scriptArgs.slice(1) : process.argv.slice(2);
const rounds = Number(args[0] || 0);
const primitive = args[1] || 'own_walk';

class Element {
  constructor(v) { this.val = v; this.next = null; }
  length() { return this.next === null ? 1 : 1 + this.next.length(); }
}
const list = {
  make_list(length) {
    if (length === 0) return null;
    const element = new Element(length);
    element.next = this.make_list(length - 1);
    return element;
  },
  is_shorter_than(x, y) {
    let xTail = x, yTail = y;
    while (yTail !== null) {
      if (xTail === null) return true;
      xTail = xTail.next;
      yTail = yTail.next;
    }
    return false;
  },
  tail(x, y, z) {
    if (this.is_shorter_than(y, x)) {
      return this.tail(this.tail(x.next, y, z),
                       this.tail(y.next, z, x),
                       this.tail(z.next, x, y));
    }
    return z;
  },
};

function own_walk() {
  const c = list.make_list(6);
  let total = 0;
  for (let i = 0; i < rounds; i++) {
    let x = c;
    while (x !== null) { total++; x = x.next; }
  }
  return total;
}
function new_and_link() {
  let total = 0;
  for (let i = 0; i < rounds; i++) {
    const x = list.make_list(6);
    if (x.val === 6 && x.next.val === 5) total++;
  }
  return total;
}
function length() {
  const b = list.make_list(10);
  let total = 0;
  for (let i = 0; i < rounds; i++) total += b.length();
  return total;
}
function direct_compare() {
  const b = list.make_list(10), c = list.make_list(6);
  const shorter = list.is_shorter_than;
  let total = 0;
  for (let i = 0; i < rounds; i++) {
    if (shorter(c, b) && !shorter(b, c)) total++;
  }
  return total;
}
function method_compare() {
  const b = list.make_list(10), c = list.make_list(6);
  let total = 0;
  for (let i = 0; i < rounds; i++) {
    if (list.is_shorter_than(c, b) && !list.is_shorter_than(b, c)) total++;
  }
  return total;
}
function tail_base() {
  const a = list.make_list(15), b = list.make_list(10), c = list.make_list(6);
  let total = 0;
  for (let i = 0; i < rounds; i++) if (list.tail(c, b, a) === a) total++;
  return total;
}
function tail_recursive() {
  const a = list.make_list(15), b = list.make_list(10), c = list.make_list(6);
  let total = 0;
  for (let i = 0; i < rounds; i++) if (list.tail(a, b, c) === b) total++;
  return total;
}

// Group the original pairs stably during setup. The measured loop reads
// the same nodes, including the same shared suffixes and terminal nulls.
function groupPairs(xs, ys, order) {
  const buckets = [];
  for (let i = 0; i < xs.length; i++) {
    const x = xs[i].val, y = ys[i].val;
    const exit = x < y ? 0 : x === y ? 1 : 2;
    const depth = Math.min(x, y);
    const key = order === 'by_exit' ? exit : order === 'by_depth' ? depth : 3 * depth + exit;
    if (!buckets[key]) buckets[key] = [];
    buckets[key].push(xs[i], ys[i]);
  }
  let pos = 0;
  for (const bucket of buckets) {
    if (!bucket) continue;
    for (let i = 0; i < bucket.length; i += 2) {
      xs[pos] = bucket[i];
      ys[pos++] = bucket[i + 1];
    }
  }
}

// Record the same pairs of suffixes as tail, using their stored lengths.
function paired_walk() {
  const xs = [], ys = [];
  function record(x, y, z) {
    xs.push(y);
    ys.push(x);
    if (y.val < x.val) {
      return record(record(x.next, y, z),
                    record(y.next, z, x),
                    record(z.next, x, y));
    }
    return z;
  }
  // See kernel.lua. Shift all lengths equally to preserve the entire call tree.
  const extra = args[2] === 'extended' ? 16 : 0;
  record(list.make_list(15 + extra), list.make_list(10 + extra), list.make_list(6 + extra));
  // Retain the last paired step, or only its exit, in original order.
  const terminal = args[2] === 'terminal';
  if (terminal || args[2] === 'single') {
    for (let i = 0; i < xs.length; i++) {
      let x = xs[i], y = ys[i];
      while (x.next && y.next) {
        x = x.next;
        y = y.next;
      }
      xs[i] = terminal ? x.next : x;
      ys[i] = terminal ? y.next : y;
    }
  }
  if (args[2] === 'by_exit' || args[2] === 'by_depth' || args[2] === 'by_both') {
    groupPairs(xs, ys, args[2]);
  }
  let total = 0;
  for (let r = 0; r < rounds; r++) {
    for (let i = 0; i < xs.length; i++) {
      if (list.is_shorter_than(xs[i], ys[i])) total += i + 1;
    }
  }
  return total;
}

const kernels = {own_walk, paired_walk, new_and_link, length, direct_compare, method_compare, tail_base, tail_recursive};
const kernel = kernels[primitive];
if (kernel === undefined) throw new Error(`unknown List primitive: ${primitive}`);
console.log(kernel());
