export interface IncomingMessage {
  readonly method: string | undefined;
  readonly url: string | undefined;
  readonly headers: Readonly<Record<string, string | readonly string[] | undefined>>;
  readonly httpVersion: string;
  setEncoding(encoding: "utf8"): IncomingMessage;
  on(event: "data", listener: (part: string) => void): IncomingMessage;
  on(event: "end", listener: () => void): IncomingMessage;
}
export interface ServerResponse {
  statusCode: number;
  setHeader(name: string, value: string | number | readonly string[]): ServerResponse;
  readonly headersSent: boolean;
  readonly writableEnded: boolean;
  getHeader(name: string): string | number | readonly string[] | undefined;
  hasHeader(name: string): boolean;
  removeHeader(name: string): void;
  on(event: "close" | "finish", listener: () => void): ServerResponse;
  write(body: string | Uint8Array): boolean;
  writeHead(status: number, headers?: Readonly<Record<string, string | number | readonly string[]>>): ServerResponse;
  end(body?: string | Uint8Array): ServerResponse;
}
export interface Server {
  listen(port: number, listening?: () => void): Server;
  close(closed?: () => void): Server;
}
export declare function createServer(answer: (request: IncomingMessage, response: ServerResponse) => void): Server;
