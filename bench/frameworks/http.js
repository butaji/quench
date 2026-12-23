// node:http as far as a request handler sees it: a real Readable request and a real Writable response, no socket.
import { Readable, Writable } from "stream";
import { EventEmitter } from "events";
export const METHODS = ["DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT", "TRACE", "CONNECT", "QUERY"];
export const STATUS_CODES = { 200: "OK", 201: "Created", 204: "No Content", 304: "Not Modified", 400: "Bad Request", 404: "Not Found", 415: "Unsupported Media Type", 500: "Internal Server Error" };
const socket = Object.assign(new EventEmitter(), { remoteAddress: "127.0.0.1", encrypted: false, readable: true, writable: true, destroy() {}, setTimeout() {}, setKeepAlive() {} });
export class IncomingMessage extends Readable {
  constructor(method, url, headers, body) { super(); this.method = method; this.url = url; this.headers = headers; this.rawHeaders = Object.entries(headers).flat(); this.b = body; this.socket = this.connection = socket; this.httpVersion = "1.1"; this.httpVersionMajor = 1; this.httpVersionMinor = 1; this.complete = false; }
  _read() { if (this.b) this.push(Buffer.from(this.b)); this.b = null; this.complete = true; this.push(null); }
}
export class ServerResponse extends Writable {
  constructor(req, done) { super(); this.req = req; this.statusCode = 200; this.h = Object.create(null); this.headersSent = false; this.socket = this.connection = socket; this.out = []; this.on("finish", () => done(this)); }
  setHeader(k, v) { this.h[k.toLowerCase()] = v; return this; }
  getHeader(k) { return this.h[k.toLowerCase()]; }
  getHeaders() { return { ...this.h }; }
  getHeaderNames() { return Object.keys(this.h); }
  hasHeader(k) { return k.toLowerCase() in this.h; }
  removeHeader(k) { delete this.h[k.toLowerCase()]; }
  appendHeader(k, v) { return this.setHeader(k, v); }
  flushHeaders() { this.headersSent = true; }
  writeHead(s, m, h) { this.statusCode = s; const o = typeof m === "object" ? m : h; if (Array.isArray(o)) { for (let i = 0; i < o.length; i += 2) this.setHeader(o[i], o[i + 1]); } else for (const k in o) this.setHeader(k, o[k]); this.headersSent = true; return this; }
  _write(c, e, f) { this.headersSent = true; this.out.push(c); f(); }
  _implicitHeader() { this.writeHead(this.statusCode); }
}
export class Server extends EventEmitter { constructor(o, f) { super(); this.f = f || o; } listen() { return this; } address() { return null; } close(f) { f && f(); } setTimeout() {} }
export const createServer = (o, f) => new Server(o, f);
export class Agent {} export const globalAgent = new Agent(); export const maxHeaderSize = 16384; export const request = () => { throw new Error("no client"); }; export const get = request;
export default { METHODS, STATUS_CODES, IncomingMessage, ServerResponse, Server, createServer, Agent, globalAgent, maxHeaderSize, request, get };
