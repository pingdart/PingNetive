"use client";

import { useState } from "react";
import { native, os, stor } from "@pingnative/core";

export default function Home() {
  const [count, setCount] = useState(0);
  const [font, setFont] = useState(stor.get("font", "magettas"));
  const [savedCount, setSavedCount] = useState(stor.get("saved_counter", "0"));
  const [actionStatus, setActionStatus] = useState("Ready");

  const [planInr, setPlanInr] = useState(499);
  const [paymentMethod, setPaymentMethod] = useState("UPI");
  const [orderSeq, setOrderSeq] = useState(1);
  const [orderId, setOrderId] = useState(stor.get("rzp_order_id", ""));
  const [paymentId, setPaymentId] = useState(stor.get("rzp_payment_id", ""));
  const [paymentStatus, setPaymentStatus] = useState(
    stor.get("rzp_status", "Idle (Frontend Razorpay Test)")
  );

  // Interactive Razorpay Checkout modal state (100% frontend Web + Native)
  const [checkoutOpen, setCheckoutOpen] = useState(false);
  const [upiId, setUpiId] = useState("success@razorpay");
  const [cardNumber, setCardNumber] = useState("4111 1111 1111 1111");
  const [selectedBank, setSelectedBank] = useState("HDFC Test Bank");
  const [customerEmail, setCustomerEmail] = useState("dev@pingnative.dev");
  const [customerPhone, setCustomerPhone] = useState("+91 9876543210");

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
    if (planInr === 499) {
      setPlanInr(999);
    } else if (planInr === 999) {
      setPlanInr(1999);
    } else {
      setPlanInr(499);
    }
  };

  const cyclePaymentMethod = () => {
    if (paymentMethod === "UPI") {
      setPaymentMethod("Card");
    } else if (paymentMethod === "Card") {
      setPaymentMethod("NetBanking");
    } else {
      setPaymentMethod("UPI");
    }
  };

  const cycleBank = () => {
    if (selectedBank === "HDFC Test Bank") {
      setSelectedBank("ICICI Test Bank");
    } else if (selectedBank === "ICICI Test Bank") {
      setSelectedBank("SBI Test Bank");
    } else {
      setSelectedBank("HDFC Test Bank");
    }
  };

  const createFrontendTestOrder = () => {
    const nextOrder = `order_rzp_test_${planInr}_${orderSeq}`;
    const paise = planInr * 100;
    const statusText = `Created ₹${planInr} (${paise} paise): ${nextOrder}`;
    setOrderSeq(orderSeq + 1);
    setOrderId(nextOrder);
    setPaymentId("");
    setPaymentStatus(statusText);
    stor.set("rzp_order_id", nextOrder);
    stor.set("rzp_payment_id", "");
    stor.set("rzp_status", statusText);
  };

  const openRazorpayCheckout = () => {
    if (!orderId) {
      const nextOrder = `order_rzp_test_${planInr}_${orderSeq}`;
      setOrderSeq(orderSeq + 1);
      setOrderId(nextOrder);
      setPaymentId("");
      stor.set("rzp_order_id", nextOrder);
      stor.set("rzp_payment_id", "");
      setPaymentStatus(`Checkout opened for ${nextOrder}`);
    }
    setCheckoutOpen(true);
  };

  const confirmRazorpayPayment = () => {
    const activeOrder = orderId ? orderId : `order_rzp_test_${planInr}_${orderSeq}`;
    const nextPayment = `pay_rzp_test_${orderSeq}_${count}`;
    const statusText = `Captured ₹${planInr} via ${paymentMethod}: ${nextPayment}`;
    setOrderId(activeOrder);
    setPaymentId(nextPayment);
    setPaymentStatus(statusText);
    setCheckoutOpen(false);
    stor.set("rzp_order_id", activeOrder);
    stor.set("rzp_payment_id", nextPayment);
    stor.set("rzp_status", statusText);
  };

  const failRazorpayPayment = () => {
    const activeOrder = orderId ? orderId : `order_rzp_test_${planInr}_${orderSeq}`;
    const statusText = `Payment failed on ${paymentMethod} for ${activeOrder} (test declined)`;
    setPaymentStatus(statusText);
    setCheckoutOpen(false);
    stor.set("rzp_status", statusText);
  };

  const closeRazorpayCheckout = () => {
    setCheckoutOpen(false);
    setPaymentStatus("Checkout dismissed by user");
  };

  const resetRazorpayTest = () => {
    setOrderId("");
    setPaymentId("");
    setCheckoutOpen(false);
    setPaymentStatus("Idle (Frontend Razorpay Test)");
    stor.set("rzp_order_id", "");
    stor.set("rzp_payment_id", "");
    stor.set("rzp_status", "Idle (Frontend Razorpay Test)");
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
        <h2 className="text-base font-semibold text-slate-900">Razorpay Frontend Test Checkout</h2>
        <p className="text-xs text-slate-600">
          Plan: ₹{planInr} INR | Method: {paymentMethod}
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
            className="bg-slate-200 text-slate-900 px-3 py-2 rounded-lg"
            onClick={cyclePaymentMethod}
          >
            Method: {paymentMethod}
          </button>
          <button
            className="bg-slate-800 text-white px-4 py-2 rounded-lg"
            onClick={createFrontendTestOrder}
          >
            Create Test Order
          </button>
          <button
            className="bg-blue-700 text-white px-4 py-2 rounded-lg"
            onClick={openRazorpayCheckout}
          >
            Pay (Open Razorpay)
          </button>
          <button
            className="bg-rose-700 text-white px-3 py-2 rounded-lg"
            onClick={resetRazorpayTest}
          >
            Clear Payment
          </button>
        </div>
      </div>

      {checkoutOpen && (
        <div className="fixed inset-0 z-50 flex flex-col items-center justify-center bg-black/50 p-4">
          <div className="w-full max-w-md rounded-2xl border border-slate-200 bg-white shadow-xl flex flex-col overflow-hidden">
            <div className="bg-blue-700 px-5 py-4 text-white flex flex-row items-center justify-between">
              <div className="flex flex-col gap-1">
                <span className="text-base font-bold">Razorpay Test Checkout</span>
                <span className="text-xs text-blue-100">
                  PingNative Store · ₹{planInr}.00 INR
                </span>
              </div>
              <button
                className="rounded-lg bg-blue-800 px-3 py-1 text-xs font-semibold text-white"
                onClick={closeRazorpayCheckout}
              >
                Close
              </button>
            </div>

            <div className="p-5 flex flex-col gap-3">
              <p className="text-xs text-slate-500">
                Order ID: {orderId ? orderId : "auto-generated"} | Key: rzp_test_frontend_demo
              </p>

              <div className="flex flex-row gap-2">
                <button
                  className={`px-3 py-2 rounded-lg text-xs font-semibold ${paymentMethod === "UPI"
                    ? "bg-blue-700 text-white"
                    : "bg-slate-100 text-slate-700"
                    }`}
                  onClick={() => setPaymentMethod("UPI")}
                >
                  UPI
                </button>
                <button
                  className={`px-3 py-2 rounded-lg text-xs font-semibold ${paymentMethod === "Card"
                    ? "bg-blue-700 text-white"
                    : "bg-slate-100 text-slate-700"
                    }`}
                  onClick={() => setPaymentMethod("Card")}
                >
                  Card
                </button>
                <button
                  className={`px-3 py-2 rounded-lg text-xs font-semibold ${paymentMethod === "NetBanking"
                    ? "bg-blue-700 text-white"
                    : "bg-slate-100 text-slate-700"
                    }`}
                  onClick={() => setPaymentMethod("NetBanking")}
                >
                  NetBanking
                </button>
              </div>

              {paymentMethod === "UPI" && (
                <div className="flex flex-col gap-1">
                  <label className="text-xs font-medium text-slate-700">UPI ID / VPA</label>
                  <input
                    value={upiId}
                    onChange={(e) => setUpiId(e.target.value)}
                    placeholder="success@razorpay"
                    className="rounded-lg border border-slate-300 px-3 py-2 text-sm text-slate-900"
                  />
                </div>
              )}

              {paymentMethod === "Card" && (
                <div className="flex flex-col gap-1">
                  <label className="text-xs font-medium text-slate-700">Test Card Number</label>
                  <input
                    value={cardNumber}
                    onChange={(e) => setCardNumber(e.target.value)}
                    placeholder="4111 1111 1111 1111"
                    className="rounded-lg border border-slate-300 px-3 py-2 text-sm text-slate-900"
                  />
                </div>
              )}

              {paymentMethod === "NetBanking" && (
                <div className="flex flex-col gap-2">
                  <p className="text-xs font-medium text-slate-700">Selected Bank: {selectedBank}</p>
                  <button
                    className="rounded-lg bg-slate-100 px-3 py-2 text-xs text-slate-800"
                    onClick={cycleBank}
                  >
                    Switch Test Bank
                  </button>
                </div>
              )}

              <div className="flex flex-col gap-2">
                <input
                  value={customerEmail}
                  onChange={(e) => setCustomerEmail(e.target.value)}
                  placeholder="Email"
                  className="rounded-lg border border-slate-300 px-3 py-2 text-xs text-slate-900"
                />
                <input
                  value={customerPhone}
                  onChange={(e) => setCustomerPhone(e.target.value)}
                  placeholder="Phone"
                  className="rounded-lg border border-slate-300 px-3 py-2 text-xs text-slate-900"
                />
              </div>

              <div className="flex flex-wrap items-center gap-2 pt-2">
                <button
                  className="bg-emerald-600 text-white px-4 py-2 rounded-lg text-sm font-semibold"
                  onClick={confirmRazorpayPayment}
                >
                  Confirm Pay ₹{planInr}
                </button>
                <button
                  className="bg-rose-600 text-white px-3 py-2 rounded-lg text-xs font-semibold"
                  onClick={failRazorpayPayment}
                >
                  Simulate Failure
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
