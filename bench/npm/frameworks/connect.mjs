import connect from "connect";
import {node, body, send} from "../serve.mjs";
const app = connect();
app.use((req, res, next) => { res.setHeader("x-bench", "1"); next(); });
app.use("/users", (req, res) => { const u = new URL(req.url, "http://x"); send(res, {id: u.pathname.slice(1), q: u.searchParams.get("q")}); });
app.use("/echo", async (req, res) => { send(res, JSON.parse(await body(req))); });
app.use("/", (req, res) => { res.setHeader("content-type", "text/plain"); res.end("hello"); });
export default node(app);
