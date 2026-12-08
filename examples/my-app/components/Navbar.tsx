"use client";

import { useState, useEffect } from "react";
import Link from "next/link";
import { SafeArea, os, stor } from "@pingnative/core";
import { usePathname } from "next/navigation";

const NAV_ITEMS = [
  { href: "/", label: "Home" },
  { href: "/dashboard", label: "Dashboard" },
  { href: "/customers", label: "Customers" },
  { href: "/login", label: "Login" },
];

export function Navbar() {
  const pathname = usePathname();
  const [menuOpen, setMenuOpen] = useState(false);
  const { isIOS, isAndroid, isWeb, isDesktop, isIOSMainApp, isTV, isWearable, width } = os;
  const [hydrated, setHydrated] = useState(false);

  useEffect(() => {
    setHydrated(true);
  }, []);

  const font = os.isWeb
    ? hydrated
      ? stor.get("font", "magettas")
      : "magettas"
    : stor.get("font", "magettas");

  return (
    <header className="border-b border-slate-200 bg-white">
      <div className="mx-auto flex max-w-7xl items-center justify-between px-6 py-4">
        <Link href="/" className={`flex items-center gap-2 text-lg font-bold text-slate-900 font-${font}`}>
          {isAndroid ? (
            <>
              {/* <span className="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-blue-600 text-sm font-bold text-white">
                AN
              </span> */}
            </>
          ) : (
            <span className="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-blue-600 text-sm font-bold text-white">
              PN
            </span>
          )}

          <span>{isAndroid ? 'PingAndroid' : 'PingNative'}</span>
        </Link>

        {isAndroid || isIOS ? (
          <>
            <button
              type="button"
              onClick={() => setMenuOpen(!menuOpen)}
              className={`rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-sm text-slate-800 font-${font}`}
            >
              {menuOpen ? "Close" : "Menu"}
            </button>

            {menuOpen && (
              <div className="fixed inset-0 flex flex-row">
                <nav className="flex h-screen w-[260px] flex-col gap-2 border-r border-slate-200 bg-white p-5">
                  <div className="flex flex-row items-center justify-between pb-3">
                    <span className="text-base font-bold text-slate-900">Menu</span>
                    <button
                      type="button"
                      onClick={() => setMenuOpen(false)}
                      className={`rounded-lg px-2 py-1 text-sm text-slate-600 font-${font}`}
                    >
                      Close
                    </button>
                  </div>

                  {NAV_ITEMS.map((item) => {
                    const active = pathname === item.href;
                    return (
                      <Link
                        key={item.href}
                        href={item.href}
                        onClick={() => setMenuOpen(false)}
                        className={`rounded-lg px-3 py-2.5 text-sm font-${font} transition-colors ${active
                          ? "bg-blue-600 text-white"
                          : "text-slate-700 hover:bg-slate-100 hover:text-slate-900"
                          }`}
                      >
                        {item.label}
                      </Link>
                    );
                  })}
                </nav>
                <div
                  onClick={() => setMenuOpen(false)}
                  className="h-screen flex-1 bg-black/40"
                />
              </div>
            )}
          </>
        ) : (
          <nav className="flex items-center gap-2">
            {NAV_ITEMS.map((item) => {
              const active = pathname === item.href;
              return (
                <Link
                  key={item.href}
                  href={item.href}
                  className={`rounded-[50px] px-3 py-2 text-sm font-${font} transition-colors ${active
                    ? "bg-blue-600 text-white"
                    : "text-slate-600 hover:bg-slate-100 hover:text-slate-900"
                    }`}
                >
                  {item.label}
                </Link>
              );
            })}
          </nav>
        )}
      </div>
    </header>
  );
}
