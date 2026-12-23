import {H3, getQuery} from "h3";
import {web} from "../serve.mjs";
const app = new H3();
app.use((e, next) => { e.res.headers.set("x-bench", "1"); return next(); });
app.get("/", () => "hello");
app.get("/users/:id", e => ({id: e.context.params.id, q: getQuery(e).q ?? null}));
app.post("/echo", e => e.req.json());
export default web(r => app.fetch(r));
