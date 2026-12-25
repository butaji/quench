// nghttp2 calls back into the program, which must leave C's registers as they were, also when it collects.
import { connect, createServer } from "node:http2";
const s = createServer(), waste = [];
s.on("stream", (st, h) => { for (let i = 0; i < 2000; i++) waste.push({ i, s: "x" + i }); if (waste.length > 30000) waste.length = 0; st.respond({ ":status": 200 }); st.end(h[":path"].repeat(200)); });
await new Promise((r) => s.listen(0, r));
const c = connect(`http://localhost:${s.address().port}`);
const ask = (path) => new Promise((r) => { let got = ""; c.request({ ":path": path }).setEncoding("utf8").on("data", (d) => { got += d; }).on("end", () => r(got === path.repeat(200))); });
const all = await Promise.all(Array.from({ length: 100 }, (_, i) => ask("/" + i)));
c.close(); s.close();
if (all.every(Boolean)) console.log("js http2 ok");
