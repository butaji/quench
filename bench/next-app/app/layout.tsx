import type { Metadata, Viewport } from "next";
import Link from "next/link";
import type { ReactNode } from "react";
import { Vitals } from "@/components/vitals";
import "./globals.css";

export const metadata: Metadata = {
  title: { default: "Reference shop", template: "%s | Reference shop" },
  description: "A Next.js app that uses the features that decide its speed.",
};
export const viewport: Viewport = { width: "device-width", initialScale: 1, colorScheme: "light dark" };

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body>
        <nav>
          <Link href="/">Home</Link>
          <Link href="/products">Products</Link>
          <Link href="/cart">Cart</Link>
        </nav>
        <main>{children}</main>
        <Vitals />
      </body>
    </html>
  );
}
