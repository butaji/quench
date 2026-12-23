import Koa from "koa";
import {node, body} from "../serve.mjs";
const app = new Koa();
app.use(async (c, next) => { c.set("x-bench", "1"); await next(); });
app.use(async c => {
    if (c.path === "/") c.body = "hello";
    else if (c.path.startsWith("/users/")) c.body = {id: c.path.slice(7), q: c.query.q ?? null};
    else if (c.path === "/echo") c.body = JSON.parse(await body(c.req));
});
export default node(app.callback());
