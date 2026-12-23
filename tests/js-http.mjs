import http, { createServer } from "node:http";
if (http.createServer !== createServer) throw new Error("two modules");
const s = createServer((q, r) => { r.end(); }); s.listen(0, () => s.close(() => console.log("js http module ok")));
