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

One pinned core, 24 December 2026, `bench.py --seconds 4`:

| | Next on Node | Next on Bun | Quench | Quench, one binary | `server.ts` on Node | `server.ts` on Bun |
|---|---|---|---|---|---|---|
| first page, ms | 452 | 478 | 11 | 9 | 103 | 41 |
| peak MB after the first page | 94 | 93 | 12 | 12 | 74 | 43 |
| peak MB after the load | 284 | 255 | 53 | 17 | 110 | 78 |
| req/s `/` | 112 | 171 | 13891 | 12888 | 25723 | 30786 |
| req/s `/products` | 1434 | 1532 | 18731 | 18509 | 36824 | 45585 |
| req/s `/products/7` | 1864 | 1864 | 29718 | 28124 | 36402 | 51281 |
| req/s `/cart` | 132 | 202 | 14687 | 15614 | 28246 | 32885 |
| req/s `/api/products` | 911 | 1438 | 9742 | 10488 | 30034 | 40658 |
| req/s `/api/search` | 1155 | 1703 | 5158 | 5987 | 25765 | 26180 |

What this compares: the first two columns run Next's own server, the others run `server.ts`, a small host over the
same build. Most of the gain in requests is the host's. On the same host code Quench starts sooner and takes less
memory than Node and Bun, and serves 1.2 to 5.1 times fewer requests per second.

What the host does not do: draw a page again after its lifetime (`/api/revalidate` answers 501), draw products that
were not built (51 to 500 answer 404), compress. Verify within a few minutes of a build: Next redraws, the host does not.
