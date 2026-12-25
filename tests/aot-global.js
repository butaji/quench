fetch("data:,global").then((r) => r.text()).then((t) => console.log("aot", t, structuredClone(["ok"])[0]));
