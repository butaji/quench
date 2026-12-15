// forms: Modes
      globalThis.tracked = 1;
      function probe() { let s = ""; for (let i = 0; i < 300; i++) s = typeof tracked + "," + typeof untracked; return s; }
      const seen = [];
      for (let round = 0; round < 3; round++) probe();
      seen.push(probe());
      globalThis.untracked = "text";
      seen.push(probe());
      globalThis.tracked = "now text";
      seen.push(probe());
      Object.defineProperty(globalThis, "tracked", { get() { return true; }, configurable: true });
      seen.push(probe());
      delete globalThis.tracked;
      seen.push(probe());
      print(seen.join(" "));
// expect: number,undefined number,string string,string boolean,string undefined,string
