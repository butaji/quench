// Requests through a framework without sockets: the framework's own entry point gets a request object and
// fills a response, so routing, middleware, body parsing and serialization are measured and the kernel's TCP is not.
import {IncomingMessage, ServerResponse} from "http";
const calls = [];
for (let i = 0; i < 10; i++) calls.push(["GET", "/", null], ["GET", `/users/${i}?q=abc`, null], ["POST", "/echo", `{"n":${i},"text":"some text"}`]);
const wants = calls.map(([m, url, body]) => body ?? (url === "/" ? "hello" : `{"id":"${url.slice(7, 8)}","q":"abc"}`));
const check = (i, status, mark, text) => {
    if (status !== 200 || mark !== "1" || text !== wants[i]) throw Error(`${calls[i].join(" ")}: ${status} ${mark} ${text}`);
    return text.length;
};
export const web = handle => async () => {
    let n = 0;
    for (let i = 0; i < calls.length; i++) {
        const [method, url, body] = calls[i];
        const r = await handle(new Request("http://localhost" + url, body === null ? {method} : {method, body, headers: {"content-type": "application/json"}}));
        n += check(i, r.status, r.headers.get("x-bench"), await r.text());
    }
    return n;
};
export const node = (handle, ready) => async () => {
    await ready;
    let n = 0;
    for (let i = 0; i < calls.length; i++) {
        const [method, url, body] = calls[i];
        n += await new Promise((ok, fail) => {
            const req = new IncomingMessage(method, url, body), res = new ServerResponse(req, text => {
                try { ok(check(i, res.statusCode, String(res.getHeader("x-bench")), text)); } catch (e) { fail(e); }
            });
            const p = handle(req, res);
            if (p && p.catch) p.catch(fail);
        });
    }
    return n;
};
export const body = req => new Promise((ok, fail) => { let s = ""; req.setEncoding("utf8"); req.on("data", d => { s += d; }); req.on("end", () => ok(s)); req.on("error", fail); });
export const send = (res, value) => { res.setHeader("content-type", "application/json"); res.end(JSON.stringify(value)); };
