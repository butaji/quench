# The reference Next.js app

A shop in TypeScript on Next 16: partial prerendering, cached components with tags and lifetimes, streamed holes,
server actions, route handlers, image and script loading, the React compiler. `npm run build` builds it with Next and
records what Next serves in `.next/quench.json`; `server.ts` serves that build.

```
npm install && npm run build
../../target/quench server.ts      # from source
npm run aot && .next/quench-app    # one binary
python3 verify.py quench           # 1284 random requests: are status, headers and body the ones Next gives?
python3 bench.py                   # the table below
```

One pinned core, 25 December 2026, `bench.py --seconds 4`:

| | Next on Node | Next on Bun | Quench | Quench, one binary | `server.ts` on Node | `server.ts` on Bun |
|---|---|---|---|---|---|---|
| first page, ms | 524 | 589 | 15 | 9 | 123 | 41 |
| peak MB after the first page | 95 | 94 | 10 | 9 | 74 | 43 |
| peak MB after the load | 280 | 260 | 17 | 15 | 108 | 76 |
| req/s `/` | 80 | 103 | 18645 | 17610 | 21514 | 27046 |
| req/s `/products` | 909 | 1061 | 31433 | 23749 | 35136 | 45277 |
| req/s `/products/7` | 1407 | 1521 | 36889 | 41774 | 38472 | 47332 |
| req/s `/cart` | 88 | 174 | 22556 | 21967 | 30279 | 33067 |
| req/s `/api/products` | 853 | 1368 | 15588 | 11881 | 25738 | 34659 |
| req/s `/api/search` | 1027 | 1235 | 6515 | 9719 | 21178 | 26723 |

What this compares: the first two columns run Next's own server, the others run `server.ts`, a small host over the
same build. Most of the gain in requests is the host's. On the same host code Quench starts sooner and takes less
memory than Node and Bun, and serves fewer requests per second: from about Node's rate on `/products/7` to 4.1 times
fewer than Bun on `/api/search`. One run each: a cell can move by a third from run to run.

A limit: of the 23 microseconds of processor time Bun takes for `/products`, 14 are the kernel's, for one receive and
one send. Twice that rate would leave less than the kernel's part alone, so no engine reaches it with these calls.

What the host does not do: draw a page again after its lifetime (`/api/revalidate` answers 501), draw products that
were not built (51 to 500 answer 404), compress. Verify within a few minutes of a build: Next redraws, the host does not.
