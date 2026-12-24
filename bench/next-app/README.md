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
| first page, ms | 481 | 498 | 14 | 7 | 110 | 40 |
| peak MB after the first page | 94 | 93 | 12 | 12 | 74 | 42 |
| peak MB after the load | 294 | 269 | 49 | 14 | 109 | 76 |
| req/s `/` | 108 | 180 | 9846 | 10771 | 23640 | 32083 |
| req/s `/products` | 1336 | 1514 | 13405 | 16322 | 30894 | 41061 |
| req/s `/products/7` | 1754 | 1783 | 23347 | 26825 | 37375 | 46682 |
| req/s `/cart` | 158 | 194 | 12908 | 11773 | 29517 | 36777 |
| req/s `/api/products` | 982 | 1380 | 10116 | 10014 | 27911 | 41045 |
| req/s `/api/search` | 1085 | 1317 | 5396 | 5166 | 23130 | 27656 |

What this compares: the first two columns run Next's own server, the others run `server.ts`, a small host over the
same build. Most of the gain in requests is the host's. On the same host code Quench starts sooner and takes less
memory than Node and Bun, and serves 1.4 to 5.4 times fewer requests per second.

What the host does not do: draw a page again after its lifetime (`/api/revalidate` answers 501), draw products that
were not built (51 to 500 answer 404), compress. Verify within a few minutes of a build: Next redraws, the host does not.
