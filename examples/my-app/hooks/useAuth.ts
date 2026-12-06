"use client";

import { useState } from "react";
import { DEMO_USERS, type LoginCredentials, type UserModel } from "../models";

export function useAuth() {
  const [user, setUser] = useState<UserModel | null>(null);
  const [error, setError] = useState<string | null>(null);

  function login(credentials: LoginCredentials): boolean {
    const email = credentials.email.trim().toLowerCase();
    if (!email || !credentials.password.trim()) {
      setError("Please enter both email and password.");
      return false;
    }

    const matched =
      DEMO_USERS.find((u) => u.email.toLowerCase() === email) ?? {
        id: "usr_guest",
        name: email.split("@")[0] || "Developer",
        email,
        role: "developer" as const,
      };

    setUser(matched);
    setError(null);
    return true;
  }

  function logout() {
    setUser(null);
    setError(null);
  }

  return {
    user,
    error,
    isAuthenticated: user !== null,
    login,
    logout,
  };
}
