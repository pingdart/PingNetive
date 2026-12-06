"use client";

import { useState, type FormEvent } from "react";
import Link from "next/link";
import { useAuth } from "../../hooks/useAuth";
import { DEMO_USERS } from "../../models";

export default function LoginPage() {
  const { user, error, isAuthenticated, login, logout } = useAuth();
  const [email, setEmail] = useState(DEMO_USERS[0].email);
  const [password, setPassword] = useState("pingnative");

  function handleSubmit(e: FormEvent) {
    e.preventDefault();
    login({ email, password });
  }

  return (
    <div className="mx-auto max-w-md rounded-xl border border-slate-200 bg-white p-6 shadow-sm">
      <h1 className="text-xl font-bold text-slate-900">Sign in to PingNative</h1>
      <p className="mt-1 text-sm text-slate-500">
        Demo authentication using the local UserModel &amp; useAuth hook.
      </p>

      {isAuthenticated && user ? (
        <div className="mt-6 flex flex-col gap-4">
          <div className="rounded-lg bg-emerald-50 p-4 text-sm text-emerald-900">
            Signed in as <strong>{user.name}</strong> ({user.email}) · role:{" "}
            <span className="font-mono">{user.role}</span>
          </div>
          <div className="flex items-center gap-3">
            <Link
              href="/dashboard"
              className="flex-1 rounded-lg bg-blue-600 px-4 py-2 text-center text-sm font-medium text-white hover:bg-blue-700"
            >
              Go to Dashboard
            </Link>
            <button
              type="button"
              onClick={logout}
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
