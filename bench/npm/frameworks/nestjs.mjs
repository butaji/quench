import "reflect-metadata";
import {Controller, Get, Post, Param, Query, Body, Module, HttpCode} from "@nestjs/common";
import {NestFactory} from "@nestjs/core";
import {node} from "../serve.mjs";
const on = (C, name, dec, ...params) => { params.forEach((p, i) => p(C.prototype, name, i)); dec(C.prototype, name, Object.getOwnPropertyDescriptor(C.prototype, name)); };
class App { root() { return "hello"; } user(id, q) { return {id, q: q ?? null}; } echo(b) { return b; } }
on(App, "root", Get("/")); on(App, "user", Get("/users/:id"), Param("id"), Query("q")); on(App, "echo", Post("/echo"), Body()); on(App, "echo", HttpCode(200));
Controller()(App);
class Root {}
Module({controllers: [App]})(Root);
let handle;
const ready = NestFactory.create(Root, {logger: false}).then(async app => { app.use((req, res, next) => { res.setHeader("x-bench", "1"); next(); }); await app.init(); handle = app.getHttpAdapter().getInstance(); });
export default node((q, s) => handle(q, s), ready);
