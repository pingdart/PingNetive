import { NextResponse } from "next/server";
import { DEMO_CUSTOMERS } from "../../../models";

export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const query = (searchParams.get("q") ?? "").trim().toLowerCase();

  const items = query
    ? DEMO_CUSTOMERS.filter(
        (c) =>
          c.name.toLowerCase().includes(query) ||
          c.company.toLowerCase().includes(query) ||
          c.city.toLowerCase().includes(query) ||
          c.tier.toLowerCase().includes(query),
      )
    : DEMO_CUSTOMERS;

  return NextResponse.json({
    ok: true,
    count: items.length,
    totalMrr: items.reduce((sum, c) => sum + c.mrr, 0),
    customers: items,
  });
}
