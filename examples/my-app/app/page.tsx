"use client";

import { useState } from "react";
import { stor } from "@pingnative/core";

export default function Home() {
  const [count, setCount] = useState(0);
  const [font, setFont] = useState(stor.get("font", "magettas"));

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

  return (
    <div
      suppressHydrationWarning
      className={`flex flex-col items-center p-8 gap-4 ${
        font === "magettas"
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

      <div className="flex flex-wrap items-center justify-center gap-3">
        <button
          className="bg-blue-500 text-white px-4 py-3 rounded-[10px]"
          onClick={() => setCount(count + 1)}
        >
          Increment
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
    </div>
  );
}
