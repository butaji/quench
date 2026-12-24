export interface IncomingMessage {
  readonly method: string | undefined;
  readonly url: string | undefined;
  readonly headers: Readonly<Record<string, string | readonly string[] | undefined>>;
  setEncoding(encoding: "utf8"): IncomingMessage;
  on(event: "data", listener: (part: string) => void): IncomingMessage;
  on(event: "end", listener: () => void): IncomingMessage;
}
export interface ServerResponse {
  statusCode: number;
  setHeader(name: string, value: string | readonly string[]): ServerResponse;
  end(body?: string | Uint8Array): ServerResponse;
}
export interface Server {
  listen(port: number, listening?: () => void): Server;
  close(closed?: () => void): Server;
}
export declare function createServer(answer: (request: IncomingMessage, response: ServerResponse) => void): Server;
