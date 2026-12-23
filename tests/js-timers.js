// Timers: order by deadline, microtasks between two timers, arguments, intervals, cancelling, unref.
const got = [], say = (x) => got.push(x);
setTimeout(say, 20, "c"); setTimeout(() => { say("a"); Promise.resolve().then(() => say("micro")); }, 1); setTimeout(say, 1, "b");
const gone = setTimeout(say, 2, "never"); clearTimeout(gone); clearTimeout(undefined);
setTimeout(() => { throw new Error("an unref timer held the program"); }, 60000).unref();
let n = 0; const every = setInterval(() => { if (++n === 3) { clearInterval(every); say("i" + n); } }, 10);
setTimeout(() => { const want = "a micro b c i3"; if (got.join(" ") !== want) throw new Error(got.join(" ") + ", want " + want); console.log("js timers ok"); }, 80);
