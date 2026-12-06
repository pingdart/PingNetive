"use client";

import { useMemo, useState } from "react";
import Link from "next/link";
import { DEMO_CUSTOMERS } from "../../models";

export default function CustomersPage() {
  const [search, setSearch] = useState("");
  const [tierFilter, setTierFilter] = useState("All");

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return DEMO_CUSTOMERS.filter((c) => {
      const matchesTier = tierFilter === "All" || c.tier === tierFilter;
      const matchesQuery =
        !q ||
        c.name.toLowerCase().includes(q) ||
        c.company.toLowerCase().includes(q) ||
        c.city.toLowerCase().includes(q);
      return matchesTier && matchesQuery;
    });
  }, [search, tierFilter]);

  const totalMrr = useMemo(
    () => filtered.reduce((acc, item) => acc + item.mrr, 0),
    [filtered],
  );

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
        <div className="flex items-center gap-3">
          <img
            src="/images/pingnative-badge.png"
            alt="PingNative CRM"
            width={44}
            height={44}
            className="h-11 w-11 rounded-xl"
          />
          <div>
            <h1 className="text-2xl font-bold text-slate-900">Customer CRM</h1>
            <p className="text-sm text-slate-500">
              Searchable cross-platform customer directory &amp; dynamic detail routes
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2 rounded-lg bg-slate-100 px-3 py-2">
          <svg
            viewBox="0 0 24 24"
            width="20"
            height="20"
            className="h-5 w-5"
          >
            <circle cx="12" cy="12" r="9" fill="#2563EB" />
            <circle cx="12" cy="12" r="4" fill="#FFFFFF" />
          </svg>
          <span className="text-sm font-semibold text-slate-800">
            Accounts: {filtered.length} · MRR ${totalMrr}
          </span>
        </div>
      </div>

      <div className="flex flex-col gap-3 rounded-xl border border-slate-200 bg-white p-4 shadow-sm sm:flex-row sm:items-center sm:justify-between">
        <input
          type="text"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          placeholder="Search name, company, or city (e.g. హైదరాబాద్)..."
          className="w-full rounded-lg border border-slate-300 px-3 py-2 text-sm focus:border-blue-500 focus:outline-none sm:max-w-sm"
        />

        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            onClick={() => setTierFilter("All")}
            className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
          >
            All Tiers
          </button>
          <button
            type="button"
            onClick={() => setTierFilter("Enterprise")}
            className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
          >
            Enterprise
          </button>
          <button
            type="button"
            onClick={() => setTierFilter("Growth")}
            className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
          >
            Growth
          </button>
          <button
            type="button"
            onClick={() => setTierFilter("Starter")}
            className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
          >
            Starter
          </button>
        </div>
      </div>

      <div className="flex flex-col gap-3">
        {filtered.map((customer) => (
          <div
            key={customer.id}
            className="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-slate-200 bg-white p-4 shadow-sm"
          >
            <div className="flex flex-col gap-1">
              <div className="flex items-center gap-2">
                <span className="text-base font-semibold text-slate-900">
                  {customer.name}
                </span>
                <span className="rounded bg-blue-50 px-2 py-0.5 text-xs font-medium text-blue-700">
                  {customer.tier}
                </span>
              </div>
              <span className="text-sm text-slate-600">
                {customer.company} · {customer.city}
              </span>
              <span className="text-xs text-slate-400">
                {customer.email} · ${customer.mrr}/mo
              </span>
            </div>

            <Link
              href={`/customers/${customer.id}`}
              className="rounded-lg bg-blue-600 px-3.5 py-2 text-xs font-semibold text-white hover:bg-blue-700"
            >
              View Profile
            </Link>
          </div>
        ))}
      </div>
    </div>
  );
}
