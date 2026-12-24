"use client";
import { useDeferredValue, useEffect, useState } from "react";
import type { Hit, Page } from "@/lib/catalog";
import { SEARCH } from "@/lib/paths";

export default function SearchBox() {
  const [text, setText] = useState("");
  const [page, setPage] = useState<Page<Hit> | null>(null);
  const query = useDeferredValue(text);
  useEffect(() => {
    const stop = new AbortController();
    fetch(`${SEARCH}?q=${encodeURIComponent(query)}`, { signal: stop.signal })
      .then((reply) => reply.json() as Promise<Page<Hit>>)
      .then(setPage, () => undefined);
    return () => stop.abort();
  }, [query]);
  return (
    <>
      <input value={text} onChange={(event) => setText(event.target.value)} placeholder="Search" autoFocus />
      <ul>{page?.items.map(({ product }) => <li key={product.id}>{product.name}</li>)}</ul>
    </>
  );
}
