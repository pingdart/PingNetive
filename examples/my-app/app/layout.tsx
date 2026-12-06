import type { ReactNode } from "react";
import { Navbar } from "../components/Navbar";
import "../styles/globals.css";

export const metadata = {
  title: "PingNative Example App",
  description: "Next.js SSR + Native AOT single codebase",
};

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body className="min-h-screen bg-slate-100 text-slate-900">
        <Navbar />
        <main className="mx-auto max-w-8xl px-6 py-8">{children}</main>
      </body>
    </html>
  );
}
