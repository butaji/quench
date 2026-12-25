function* upTo(n) { for (let i = 0; i < n; i++) yield i; }
let sum = 0;
outer: for (const x of upTo(10)) {
  switch (x % 4) { case 1: continue outer; case 3: if (x > 6) break outer; default: sum += x; }
}
console.log(sum);
Promise.resolve(3).then((v) => console.log("later", v));
(async () => { for await (const v of upTo(2)) console.log("async", v); })();
