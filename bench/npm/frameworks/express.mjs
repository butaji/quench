import express from "express";
import {node} from "../serve.mjs";
const app = express();
app.use((req, res, next) => { res.setHeader("x-bench", "1"); next(); });
app.get("/", (req, res) => { res.send("hello"); });
app.get("/users/:id", (req, res) => { res.json({id: req.params.id, q: req.query.q ?? null}); });
app.post("/echo", express.json(), (req, res) => { res.json(req.body); });
export default node(app);
