import Hapi from "@hapi/hapi";
import {node} from "../serve.mjs";
const app = Hapi.server({debug: {request: ["error"]}});
app.ext("onPreResponse", (req, h) => { if (req.response.isBoom) throw req.response; req.response.header("x-bench", "1"); return h.continue; });
app.route({method: "GET", path: "/", handler: () => "hello"});
app.route({method: "GET", path: "/users/{id}", handler: req => ({id: req.params.id, q: req.query.q ?? null})});
app.route({method: "POST", path: "/echo", handler: req => req.payload});
export default node((q, s) => app.listener.emit("request", q, s), app.initialize());
