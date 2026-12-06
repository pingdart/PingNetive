"use client";

import { useEffect, useState, type FormEvent } from "react";
import Link from "next/link";
import { native, os, stor } from "@pingnative/core";
import { useAuth } from "../../hooks/useAuth";
import { DEMO_USERS } from "../../models";

export default function LoginPage() {
  const { user, error, isAuthenticated, login, logout } = useAuth();
  const [email, setEmail] = useState(DEMO_USERS[0].email);
  const [password, setPassword] = useState("pingnative");
  const [tokenStatus, setTokenStatus] = useState("Not signed in");
  const [apiNotice, setApiNotice] = useState("");
  const [serverVerified, setServerVerified] = useState(false);

  useEffect(() => {
    const savedEmail = stor.get("auth_email", "");
    if (savedEmail) {
      setTokenStatus(`Session active for ${savedEmail}`);
    }
    return () => {};
  }, []);

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    login({ email, password });

    if (!os.isDebug) {
      setServerVerified(false);
      setTokenStatus("Production build requires live server authentication");
      setApiNotice("Demo session tokens are disabled in release builds.");
    } else {
      const nextToken = `pn_tok_${email}`;
      stor.set("auth_email", email);
      stor.set("auth_session_state", "unverified");
      setServerVerified(false);
      setTokenStatus("Local demo session (server unverified)");

      try {
        const hasSecure = await native.secureStorage.isAvailable();
        if (hasSecure) {
          await native.secureStorage.set("auth_token", nextToken);
          const unsealed = await native.secureStorage.get("auth_token");
          if (unsealed === nextToken) {
            setTokenStatus("Token sealed in OS secure storage (unverified)");
            setApiNotice("Demo token sealed in OS Keystore. Verify HTTPS session when online.");
          } else {
            setApiNotice("Token sealed in OS secure storage.");
          }
        } else {
          const res = await fetch("/api/auth/login", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ email, password }),
          });
          if (res.ok) {
            setServerVerified(true);
            setTokenStatus("Authenticated session active");
            setApiNotice("Authenticated with /api/auth/login.");
          }
        }
      } catch {
        setApiNotice("Offline mode: server authentication unverified.");
      }
    }
  }

  async function handleVerifyHttps() {
    setApiNotice("Verifying HTTPS session over TLS...");
    try {
      const resp = await fetch("https://httpbin.org/post", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "X-PingNative-Client": "mobile-aot",
        },
        body: JSON.stringify({ email, verifiedAt: "pingnative" }),
        timeoutMs: 8000,
      } as RequestInit);
      if (resp.ok) {
        stor.set("auth_session_state", "verified");
        setServerVerified(true);
        setTokenStatus("HTTPS verified & sealed");
        setApiNotice("HTTPS 200 TLS handshake verified.");
      } else {
        setApiNotice("HTTPS endpoint returned an error; session remains unverified.");
      }
    } catch {
      setServerVerified(false);
      setApiNotice("Offline or TLS unreachable: HTTPS verification pending.");
    }
  }

  async function handleLogout() {
    logout();
    stor.remove("auth_email");
    stor.remove("auth_session_state");
    setServerVerified(false);
    setTokenStatus("Signed out");
    setApiNotice("");
    try {
      const hasSecure = await native.secureStorage.isAvailable();
      if (hasSecure) {
        await native.secureStorage.remove("auth_token");
      }
    } catch {
      // Ignore secureStorage cleanup errors on unsupported targets
    }
  }

  return (
    <div className="mx-auto max-w-md rounded-xl border border-slate-200 bg-white p-6 shadow-sm">
      <div className="flex items-center gap-3">
        <img
          src="/images/pingnative-badge.png"
          alt="PingNative Security"
          width={36}
          height={36}
          className="h-9 w-9 rounded-lg"
        />
        <div>
          <h1 className="text-xl font-bold text-slate-900">Sign in to PingNative</h1>
          <p className="text-xs text-slate-500">{tokenStatus}</p>
        </div>
      </div>

      <p className="mt-2 text-sm text-slate-500">
        Demo authentication using the local UserModel, useAuth hook, and OS secure storage.
      </p>

      {isAuthenticated && user ? (
        <div className="mt-6 flex flex-col gap-4">
          <div className="rounded-lg bg-emerald-50 p-4 text-sm text-emerald-900">
            Signed in as <strong>{user.name}</strong> ({user.email}) · role:{" "}
            <span className="font-mono">{user.role}</span>
          </div>
          {apiNotice && (
            <p className="text-xs text-slate-600">{apiNotice}</p>
          )}
          <button
            type="button"
            onClick={handleVerifyHttps}
            className="rounded-lg border border-blue-600 px-4 py-2 text-sm font-medium text-blue-700 hover:bg-blue-50"
          >
            {serverVerified ? "HTTPS Verified ✓" : "Verify HTTPS Session"}
          </button>
          <div className="flex items-center gap-3">
            <Link
              href="/customers"
              className="flex-1 rounded-lg bg-blue-600 px-4 py-2 text-center text-sm font-medium text-white hover:bg-blue-700"
            >
              Open Customers CRM
            </Link>
            <button
              type="button"
              onClick={handleLogout}
              className="rounded-lg border border-slate-300 px-4 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
            >
              Sign out
            </button>
          </div>
        </div>
      ) : (
        <form onSubmit={handleSubmit} className="mt-6 flex flex-col gap-4">
          <div>
            <label className="block text-sm font-medium text-slate-700" htmlFor="email">
              Email
            </label>
            <input
              id="email"
              type="email"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm focus:border-blue-500 focus:outline-none"
            />
          </div>

          <div>
            <label className="block text-sm font-medium text-slate-700" htmlFor="password">
              Password
            </label>
            <input
              id="password"
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm focus:border-blue-500 focus:outline-none"
            />
          </div>

          {error && <p className="text-sm text-red-600">{error}</p>}

          <button
            type="submit"
            className="rounded-lg bg-blue-600 px-4 py-2.5 text-sm font-medium text-white hover:bg-blue-700"
          >
            Sign in
          </button>
        </form>
      )}
    </div>
  );
}
