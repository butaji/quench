var t = {};
if (t.next) console.log("unexpected"); else console.log("absent");
if (!t.next) console.log("empty"); else console.log("unexpected");
