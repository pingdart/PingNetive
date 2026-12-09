"use client";

import { useEffect, useState } from "react";
import { native, os, stor } from "@pingnative/core";

type RazorpayPaymentResponse = {
  razorpay_payment_id: string;
  razorpay_order_id: string;
  razorpay_signature: string;
};

type RazorpayCheckoutOptions = {
  key: string;
  amount: number;
  currency: string;
  name: string;
  description: string;
  order_id: string;
  prefill: {
    email: string;
    contact: string;
  };
  theme: {
    color: string;
  };
  handler: (response: RazorpayPaymentResponse) => void;
  modal: {
    ondismiss: () => void;
  };
};

type RazorpayCheckout = {
  open: () => void;
  on: (
    event: "payment.failed",
    handler: (response: { error?: { description?: string } }) => void,
  ) => void;
};

type RazorpayOrderApiData = {
  error?: string;
  keyId?: string;
  order?: {
    id: string;
    amount: number;
    currency: string;
  };
};

type RazorpayVerifyApiData = {
  error?: string;
  ok?: boolean;
  paymentId?: string;
  orderId?: string;
};

declare global {
  interface Window {
    Razorpay?: new (options: RazorpayCheckoutOptions) => RazorpayCheckout;
  }
};

export default function Home() {
  const [count, setCount] = useState(0);
  const [font, setFont] = useState(stor.get("font", "magettas"));
  const [savedCount, setSavedCount] = useState(stor.get("saved_counter", "0"));
  const [actionStatus, setActionStatus] = useState("Ready");

  const [planInr, setPlanInr] = useState(499);
  const [orderId, setOrderId] = useState(stor.get("rzp_checkout_order_id", ""));
  const [paymentId, setPaymentId] = useState(stor.get("rzp_checkout_payment_id", ""));
  const [paymentStatus, setPaymentStatus] = useState(
    stor.get("rzp_checkout_status", "Idle (Razorpay Test)")
  );
  const [razorpayLoaded, setRazorpayLoaded] = useState(false);
  const [paymentBusy, setPaymentBusy] = useState(false);
  const [customerEmail, setCustomerEmail] = useState("dev@pingnative.dev");
  const [customerPhone, setCustomerPhone] = useState("+91 9876543210");

  useEffect(() => {
    if (window.Razorpay) {
      setRazorpayLoaded(true);
      return;
    }

    const existingScript = document.querySelector("script[data-razorpay-checkout]");
    if (existingScript) return;

    const script = document.createElement("script");
    script.src = "https://checkout.razorpay.com/v1/checkout.js";
    script.async = true;
    script.dataset.razorpayCheckout = "true";
    script.onload = () => setRazorpayLoaded(true);
    script.onerror = () => setPaymentStatus("Could not load Razorpay Checkout.");
    document.body.appendChild(script);
  }, []);

  const changefont = () => {
    const current = stor.get("font", "magettas");
    if (current === "magettas") {
      stor.set("font", "sans");
      setFont("sans");
    } else if (current === "sans") {
      stor.set("font", "serif");
      setFont("serif");
    } else if (current === "serif") {
      stor.set("font", "mono");
      setFont("mono");
    } else {
      stor.set("font", "magettas");
      setFont("magettas");
    }
  };

  const incrementByFive = () => {
    setCount(count + 5);
    setActionStatus("Added +5");
  };

  const decrementCounter = () => {
    if (count > 0) {
      setCount(count - 1);
      setActionStatus("Decremented -1");
    } else {
      setActionStatus("Counter already at 0");
    }
  };

  const saveCounterSnapshot = () => {
    const snapshot = `${count}`;
    stor.set("saved_counter", snapshot);
    setSavedCount(snapshot);
    setActionStatus(`Saved snapshot: ${snapshot}`);
  };

  const doubleCounter = () => {
    const doubled = count * 2;
    setCount(doubled);
    setActionStatus(`Doubled counter to ${doubled}`);
  };

  const copySummary = async () => {
    const targetLabel = os.isWeb ? "web" : "native";
    const summary = `PingNative Counter=${count}, Font=${font}, Target=${targetLabel}`;
    try {
      await native.clipboard.write(summary);
      setActionStatus("Copied counter summary to clipboard");
    } catch {
      setActionStatus(`Summary ready: ${summary}`);
    }
  };

  const cyclePlanAmount = () => {
    setOrderId("");
    setPaymentId("");
    stor.set("rzp_checkout_order_id", "");
    stor.set("rzp_checkout_payment_id", "");
    if (planInr === 499) {
      setPlanInr(999);
    } else if (planInr === 999) {
      setPlanInr(1999);
    } else {
      setPlanInr(499);
    }
  };

  const resetRazorpayTest = () => {
    setOrderId("");
    setPaymentId("");
    setPaymentBusy(false);
    setPaymentStatus("Idle (Razorpay Test)");
    stor.set("rzp_checkout_order_id", "");
    stor.set("rzp_checkout_payment_id", "");
    stor.set("rzp_checkout_status", "Idle (Razorpay Test)");
  };

  const openRazorpayCheckout = async () => {
    if (!razorpayLoaded || !window.Razorpay) {
      setPaymentStatus("Razorpay Checkout is still loading.");
      return;
    }

    setPaymentBusy(true);
    setPaymentStatus("Creating Razorpay test order...");
    try {
      const apiBaseUrl = os.isWeb ? "" : "http://localhost:3000";
      const orderResponse = await fetch(`${apiBaseUrl}/api/razorpay/order`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ amount: planInr * 100 }),
      });
      const orderData: RazorpayOrderApiData = await orderResponse.json();

      if (!orderResponse.ok || !orderData.order || !orderData.keyId) {
        throw new Error(orderData.error || "Could not create Razorpay order");
      }

      const nextOrderId = orderData.order.id;
      setOrderId(nextOrderId);
      setPaymentId("");
      stor.set("rzp_checkout_order_id", nextOrderId);
      stor.set("rzp_checkout_payment_id", "");

      const checkout = new window.Razorpay({
        key: orderData.keyId,
        amount: orderData.order.amount,
        currency: orderData.order.currency,
        name: "PingNative Store",
        description: `PingNative plan - INR ${planInr}`,
        order_id: nextOrderId,
        prefill: {
          email: customerEmail,
          contact: customerPhone.replace(/\D/g, ""),
        },
        theme: { color: "#1d4ed8" },
        handler: async (response) => {
          setPaymentStatus("Verifying Razorpay payment...");
          try {
            const verifyResponse = await fetch(`${apiBaseUrl}/api/razorpay/verify`, {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify(response),
            });
            const verifyData: RazorpayVerifyApiData = await verifyResponse.json();

            if (!verifyResponse.ok || !verifyData.ok) {
              setPaymentBusy(false);
              setPaymentStatus(verifyData.error || "Payment verification failed.");
              return;
            }

            setPaymentBusy(false);
            setPaymentId(response.razorpay_payment_id);
            setPaymentStatus(`Payment verified: ${response.razorpay_payment_id}`);
            stor.set("rzp_checkout_payment_id", response.razorpay_payment_id);
            stor.set("rzp_checkout_status", `Payment verified: ${response.razorpay_payment_id}`);
          } catch {
            setPaymentBusy(false);
            setPaymentStatus("Could not verify Razorpay payment.");
            stor.set("rzp_checkout_status", "Could not verify Razorpay payment.");
          }
        },
        modal: {
          ondismiss: () => {
            setPaymentBusy(false);
            setPaymentStatus("Checkout dismissed by user.");
          },
        },
      });

      checkout.on("payment.failed", (response) => {
        setPaymentBusy(false);
        const statusText = response.error?.description || "Razorpay payment failed.";
        setPaymentStatus(statusText);
        stor.set("rzp_checkout_status", statusText);
      });
      checkout.open();
      setPaymentStatus(`Checkout opened for ${nextOrderId}`);
    } catch (error) {
      setPaymentBusy(false);
      const message = error instanceof Error ? error.message : "Could not open Razorpay Checkout.";
      setPaymentStatus(message);
      stor.set("rzp_checkout_status", message);
    }
  };

  return (
    <div
      suppressHydrationWarning
      className={`flex flex-col items-center p-8 gap-4 ${font === "magettas"
        ? "font-display"
        : font === "sans"
          ? "font-sans"
          : font === "serif"
            ? "font-serif"
            : "font-mono"
        }`}
    >
      <h1 className="text-2xl font-bold text-slate-900">Counter: {count}</h1>
      <p suppressHydrationWarning className="text-sm text-slate-600 text-center">
        Active Font: {font === "magettas" ? "Magettas (Custom)" : font === "sans" ? "System Sans" : font === "serif" ? "System Serif" : "Monospace"}
      </p>

      <img src="../public/images/test.png" alt="Test Image" width={800} height={200} style={{ borderRadius: "10px" }} />

      <div className="flex flex-wrap items-center justify-center gap-3">
        <button
          className="bg-blue-500 text-white px-4 py-3 rounded-[10px]"
          onClick={() => setCount(count + 1)}
        >
          Increment
        </button>

        <button
          className="bg-indigo-600 text-white px-4 py-3 rounded-[10px]"
          onClick={incrementByFive}
        >
          +5 Step
        </button>

        <button
          className="bg-amber-600 text-white px-4 py-3 rounded-[10px]"
          onClick={decrementCounter}
        >
          -1 Step
        </button>

        <button
          className="bg-slate-800 text-white p-4 rounded-lg"
          onClick={() => setCount(0)}
        >
          Reset
        </button>

        <button
          className="bg-emerald-600 text-white px-4 py-3 rounded-lg"
          onClick={changefont}
        >
          Change Font
        </button>
      </div>

      <div className="flex flex-wrap items-center justify-center gap-3">
        <button
          className="bg-slate-700 text-white px-4 py-2 rounded-lg"
          onClick={saveCounterSnapshot}
        >
          Save Snapshot
        </button>

        <button
          className="bg-violet-700 text-white px-4 py-2 rounded-lg"
          onClick={doubleCounter}
        >
          Double (x2)
        </button>

        <button
          className="bg-cyan-700 text-white px-4 py-2 rounded-lg"
          onClick={copySummary}
        >
          Copy Summary
        </button>
      </div>

      <p className="text-xs text-slate-500 text-center">
        Saved Snapshot: {savedCount} | Status: {actionStatus}
      </p>

      <div className="w-full max-w-xl rounded-xl border border-slate-200 bg-white p-5 flex flex-col gap-3">
        <h2 className="text-base font-semibold text-slate-900">Razorpay Embedded Test Checkout</h2>
        <p className="text-xs text-slate-600">
          Plan: ₹{planInr} INR | Test mode
        </p>
        <p className="text-xs text-slate-600">
          {razorpayLoaded ? "Razorpay Checkout is ready." : "Loading Razorpay Checkout..."}
        </p>
        <p suppressHydrationWarning className="text-xs text-slate-700">
          {paymentStatus}
        </p>
        <p suppressHydrationWarning className="text-xs text-slate-500">
          Order: {orderId ? orderId : "none"} | Payment: {paymentId ? paymentId : "none"}
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <button
            className="bg-slate-200 text-slate-900 px-3 py-2 rounded-lg"
            onClick={cyclePlanAmount}
          >
            Plan ₹{planInr}
          </button>
          <button
            className={`px-4 py-2 rounded-lg text-white ${paymentBusy ? "bg-slate-500" : "bg-blue-700"}`}
            onClick={openRazorpayCheckout}
            disabled={paymentBusy}
          >
            Pay with Razorpay
          </button>
          <button
            className="bg-rose-700 text-white px-3 py-2 rounded-lg"
            onClick={resetRazorpayTest}
          >
            Clear Payment
          </button>
        </div>
        <div className="flex flex-col sm:flex-row gap-2">
          <input
            value={customerEmail}
            onChange={(event) => setCustomerEmail(event.target.value)}
            placeholder="Customer email"
            className="min-w-0 flex-1 rounded-lg border border-slate-300 px-3 py-2 text-xs text-slate-900"
          />
          <input
            value={customerPhone}
            onChange={(event) => setCustomerPhone(event.target.value)}
            placeholder="Customer phone"
            className="min-w-0 flex-1 rounded-lg border border-slate-300 px-3 py-2 text-xs text-slate-900"
          />
        </div>
      </div>

    </div>
  );
}
