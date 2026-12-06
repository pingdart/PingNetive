"use client";

import { useEffect, useState, type FormEvent } from "react";
import Link from "next/link";
import { native, stor } from "@pingnative/core";
import { useAuth } from "../../hooks/useAuth";
import { DEMO_USERS } from "../../models";

export default function LoginPage() {
  const { user, error, isAuthenticated, login, logout } = useAuth();
  const [email, setEmail] = useState(DEMO_USERS[0].email);
  const [password, setPassword] = useState("pingnative");
  const [tokenStatus, setTokenStatus] = useState("Not signed in");
  const [apiNotice, setApiNotice] = useState("");

  useEffect(() => {
    const saved = stor.get("auth_token", "");
    if (saved) {
      setTokenStatus(`Session active (${saved})`);
    }
    return () => {};
  }, []);

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    login({ email, password });

    const nextToken = `pn_tok_${email}`;
    stor.set("auth_token", nextToken);
    stor.set("auth_email", email);
    setTokenStatus(`Session stored (${nextToken})`);

    try {
      const hasSecure = await native.secureStorage.isAvailable();
      if (hasSecure) {
        await native.secureStorage.set("auth_token", nextToken);
        const unsealed = await native.secureStorage.get("auth_token");
        if (unsealed === nextToken) {
          setApiNotice("Token sealed & verified in OS secure storage.");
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
          setApiNotice("Authenticated with /api/auth/login.");
        }
      }
    } catch {
      setApiNotice("Offline demo session active.");
    }
  }

  async function handleLogout() {
    logout();
    stor.remove("auth_token");
    stor.remove("auth_email");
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
