// The server that tests/js-http.py talks to. It prints the port it got; GET /close ends it.
const { createServer, STATUS_CODES } = require("node:http");
const lost = [];
const routes = {
  "/echo": (q, s) => { let b = ""; q.on("data", (c) => { b += c; }).on("end", () => s.end(q.method + " " + b)); },
  "/bytes": (q, s) => { const all = []; q.on("data", (c) => all.push(...c)); q.on("end", () => s.end(new Uint8Array(all.reverse()))); },
  "/for": async (q, s) => { q.setEncoding("utf8"); let b = ""; for await (const c of q) b += c; s.end(b.toUpperCase()); },
  "/pipe": (q, s) => { q.pipe(s); },
  "/headers": (q, s) => { s.setHeader("X-List", ["a", "b"]); s.setHeader("Set-Cookie", ["c=1", "d=2"]); s.removeHeader("x-gone"); s.writeHead(201, "Made", { "Content-Type": "application/json" }); s.end(JSON.stringify(q.headers)); },
  "/parts": (q, s) => { s.write("one"); setTimeout(() => { s.write("tw\u00f6"); s.end("\u{1F600}"); }, 5); },
  "/big": (q, s) => { const part = "x".repeat(1 << 20); let n = 0; const more = () => { while (n < 8) { n++; if (!s.write(part)) { s.once("drain", more); return; } } s.end(); }; more(); },
  "/bad": (q, s) => { let said = ""; for (const v of ["a\r\nX-In: 1", "a\nb", "\u20ac"]) try { s.setHeader("X", v); said += "took "; } catch (e) { said += e.name + " "; } try { s.setHeader("a b", "1"); said += "took"; } catch (e) { said += e.name; } s.end(said); },
  "/none": (q, s) => { s.statusCode = 204; s.end("not sent"); },
  "/hang": (q, s) => { s.on("close", () => lost.push(s.writableEnded)); },
  "/lost": (q, s) => { s.end(JSON.stringify(lost)); },
  "/peer": (q, s) => { s.end(q.socket.remoteAddress + " " + q.httpVersion); },
  "/twice": (q, s) => { s.end("1"); let e = ""; try { s.setHeader("a", "b"); } catch (x) { e = x.name + " " + x.code; } if (e !== "Error ERR_HTTP_HEADERS_SENT" || !s.headersSent) throw new Error("headers after end"); },
  "/close": (q, s) => { s.end("bye"); server.close(() => console.log("closed " + server.listening)); },
};
const server = createServer((q, s) => { const f = routes[q.url.split("?")[0]]; if (f) f(q, s); else { s.statusCode = 404; s.end(STATUS_CODES[404] + " " + q.url); } });
server.listen(0, "127.0.0.1", () => {
  const { port } = server.address(), second = createServer();
  second.on("error", (e) => { if (e.code !== "EADDRINUSE") throw e; console.log("port " + port); }).listen(port, "127.0.0.1");
});
