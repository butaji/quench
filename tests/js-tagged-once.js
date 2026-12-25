// A tagged template hands over the same object at every round, whether the round is interpreted or compiled, and another one at another place.
const met = new Set(), tag = t => { met.add(t); return t; };
const here = a => tag`x${a}y`, there = a => tag`x${a}y`;
for (let i = 0; i < 200000; i++) here(i);
if (met.size !== 1) throw new Error("function: " + met.size);
for (let i = 0; i < 200000; i++) { here(i); tag`h${i}t`; }
if (met.size !== 2) throw new Error("loop: " + met.size);
if (there(1) === here(1)) throw new Error("two places, one object");
const made = () => new Function("tag", "return tag`e`");
if (made()(tag) === made()(tag)) throw new Error("two programs, one object");
console.log("js tagged once ok");
