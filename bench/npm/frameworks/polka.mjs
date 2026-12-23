import polka from "polka";
import {node, body, send} from "../serve.mjs";
const app = polka();
app.use((req, res, next) => { res.setHeader("x-bench", "1"); next(); });
app.get("/", (req, res) => { res.end("hello"); });
app.get("/users/:id", (req, res) => { send(res, {id: req.params.id, q: req.query.q ?? null}); });
app.post("/echo", async (req, res) => { send(res, JSON.parse(await body(req))); });
export default node(app.handler.bind(app));
