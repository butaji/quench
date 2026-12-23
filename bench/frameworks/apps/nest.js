import "reflect-metadata"; import { NestFactory } from "@nestjs/core"; import * as nest from "@nestjs/common"; import { HTTP, drive, node } from "../drive.js";
class Routes {} class App {}
for (const { what, method, path, header, answer } of HTTP) {
  Routes.prototype[what] = function (params, query, body) { return answer(params, query, body); };
  const at = Object.getOwnPropertyDescriptor(Routes.prototype, what), verb = nest[method[0].toUpperCase() + method.slice(1)];
  for (const d of [verb(path), ...(header ? [nest.Header(...header)] : [])]) d(Routes.prototype, what, at);
  [nest.Param, nest.Query, nest.Body].forEach((d, i) => d()(Routes.prototype, what, i));
}
nest.Controller()(Routes); nest.Module({ controllers: [Routes] })(App);
NestFactory.create(App, { logger: false, abortOnError: false }).then(async (a) => { const e = a.getHttpAdapter().getInstance(); e.disable("etag"); await a.init(); drive(node(e)); }).catch((e) => console.log("FAIL", e.stack));
