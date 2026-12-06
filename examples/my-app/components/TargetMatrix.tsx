import type { CompilationTargetModel } from "../models";

export function TargetMatrix({ targets }: { targets: CompilationTargetModel[] }) {
  return (
    <div className="overflow-hidden rounded-xl border border-slate-200 bg-white shadow-sm">
      <div className="border-b border-slate-200 px-5 py-4">
        <h2 className="text-base font-semibold text-slate-900">
          Compilation &amp; Rendering Targets
        </h2>
      </div>
      <div className="divide-y divide-slate-100">
        {targets.map((t) => (
          <div
            key={t.platform}
            className="flex flex-wrap items-center justify-between gap-4 px-5 py-3.5"
          >
            <div>
              <p className="text-sm font-semibold capitalize text-slate-900">{t.platform}</p>
              <p className="text-xs text-slate-500">
                {t.runtime} · {t.renderer}
              </p>
            </div>
            <div className="flex items-center gap-2">
              <span className="rounded-full bg-slate-100 px-2.5 py-1 text-xs font-medium text-slate-700">
                {t.jsEngineUsed ? "React DOM" : "No JS Engine"}
              </span>
              <span
                className={`rounded-full px-2.5 py-1 text-xs font-medium ${
                  t.status === "ready"
                    ? "bg-emerald-50 text-emerald-700"
                    : "bg-amber-50 text-amber-700"
                }`}
              >
                {t.status}
              </span>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
