import type { NextConfig } from "next";

const config: NextConfig = {
  cacheComponents: true, // partial prerendering: a static shell with streamed holes
  partialPrefetching: true, // the shell of a link is fetched ahead, its holes on the visit
  reactCompiler: true, // automatic memoization in client components
  poweredByHeader: false,
  output: "standalone",
  images: { formats: ["image/avif", "image/webp"], minimumCacheTTL: 86_400 },
};

export default config;
