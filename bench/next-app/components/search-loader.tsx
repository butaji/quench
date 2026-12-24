"use client";
import dynamic from "next/dynamic";
import { useState } from "react";

// The search code is fetched when the visitor asks for it, not with the page.
const SearchBox = dynamic(() => import("./search-box"), { loading: () => <p>Loading search</p>, ssr: false });

export function SearchLoader() {
  const [open, setOpen] = useState(false);
  return open ? <SearchBox /> : <button onClick={() => setOpen(true)}>Search</button>;
}
