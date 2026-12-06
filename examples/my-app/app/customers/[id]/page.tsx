"use client";

import Link from "next/link";
import { useParams, useRouter } from "next/navigation";
import { DEMO_CUSTOMERS } from "../../../models";

export default function CustomerDetailPage() {
  const params = useParams<{ id: string }>();
  const router = useRouter();
  const customerId = params.id ?? "cust_01";
  const customer = DEMO_CUSTOMERS.find((c) => c.id === customerId) ?? DEMO_CUSTOMERS[0];

  return (
    <div className="mx-auto max-w-xl rounded-xl border border-slate-200 bg-white p-6 shadow-sm">
      <div className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <img
            src="/images/pingnative-badge.png"
            alt={customer.company}
            width={48}
            height={48}
            className="h-12 w-12 rounded-xl"
          />
          <div>
            <h1 className="text-xl font-bold text-slate-900">{customer.name}</h1>
            <p className="text-sm text-slate-500">{customer.company}</p>
          </div>
        </div>

        <svg viewBox="0 0 24 24" width="24" height="24" className="h-6 w-6">
          <rect x="3" y="3" width="18" height="18" rx="4" fill="#DBEAFE" />
          <circle cx="12" cy="12" r="5" fill="#2563EB" />
        </svg>
      </div>

      <div className="mt-5 flex flex-col gap-2 rounded-lg bg-slate-50 p-4 text-sm text-slate-700">
        <div>
          <strong>Customer ID :</strong> {customer.id}
        </div>
        <div>
          <strong>Tier :</strong> {customer.tier} ({customer.status})
        </div>
        <div>
          <strong>City :</strong> {customer.city}
        </div>
        <div>
          <strong>Email:</strong> {customer.email}
        </div>
        <div>
          <strong>Monthly Revenue:</strong> ${customer.mrr}
        </div>
        <div>
          <strong>Notes:</strong> {customer.notes}
        </div>
      </div>

      <div className="mt-5 flex items-center gap-3">
        <button
          type="button"
          onClick={() => router.back()}
          className="rounded-lg border border-slate-300 px-4 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
        >
          Back
        </button>
        <Link
          href="/customers"
          className="rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700"
        >
          All Customers
        </Link>
      </div>
    </div>
  );
}
