import { NextResponse } from "next/server";
import { DEMO_USERS } from "../../../../models";

export async function POST(request: Request) {
  try {
    const body = (await request.json()) as {
      email?: string;
      password?: string;
    };
    const email = (body.email ?? "").trim().toLowerCase();
    const password = (body.password ?? "").trim();

    if (!email || password.length < 4) {
      return NextResponse.json(
        { ok: false, error: "Valid email and password (4+ chars) are required." },
        { status: 400 },
      );
    }

    const matched = DEMO_USERS.find((u) => u.email.toLowerCase() === email);
    const user = matched ?? {
      id: "usr_custom",
      name: email.split("@")[0] || "Demo User",
      email,
      role: "Member",
    };

    return NextResponse.json({
      ok: true,
      token: `pn_tok_${user.id}_2026`,
      user,
    });
  } catch {
    return NextResponse.json(
      { ok: false, error: "Invalid JSON payload." },
      { status: 400 },
    );
  }
}
