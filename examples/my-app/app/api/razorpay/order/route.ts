import Razorpay from "razorpay";
import { NextResponse } from "next/server";

const ALLOWED_AMOUNTS_PAISE = new Set([49900, 99900, 199900]);

export async function POST(request: Request) {
  const keyId = process.env.RAZORPAY_KEY_ID;
  const keySecret = process.env.RAZORPAY_KEY_SECRET;

  if (!keyId || !keySecret) {
    return NextResponse.json(
      { error: "Razorpay test credentials are not configured on the server." },
      { status: 500 },
    );
  }

  if (!keyId.startsWith("rzp_test_")) {
    return NextResponse.json(
      { error: "RAZORPAY_KEY_ID must be a Razorpay test key." },
      { status: 500 },
    );
  }

  try {
    const body = await request.json();
    const amount = Number(body.amount);

    if (!ALLOWED_AMOUNTS_PAISE.has(amount)) {
      return NextResponse.json(
        { error: "Amount is not a supported plan price." },
        { status: 400 },
      );
    }

    const razorpay = new Razorpay({
      key_id: keyId,
      key_secret: keySecret,
    });
    const order = await razorpay.orders.create({
      amount,
      currency: "INR",
      receipt: `pingnative_${Date.now()}`,
    });

    return NextResponse.json({
      ok: true,
      keyId,
      order: {
        id: order.id,
        amount: order.amount,
        currency: order.currency,
      },
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : "Could not create Razorpay order";
    return NextResponse.json({ error: message }, { status: 502 });
  }
}
