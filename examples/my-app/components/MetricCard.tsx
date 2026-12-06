import type { DashboardMetric } from "../models";

export function MetricCard({ metric }: { metric: DashboardMetric }) {
  return (
    <div className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
      <p className="text-sm font-medium text-slate-500">{metric.label}</p>
      <p className="mt-2 text-2xl font-bold text-slate-900">{metric.value}</p>
      <p className="mt-1 text-xs text-slate-500">{metric.detail}</p>
    </div>
  );
}
