import Link from "next/link";
import { SafeArea, os } from "@pingnative/core";
import { MetricCard } from "../../components/MetricCard";
import { TargetMatrix } from "../../components/TargetMatrix";
import {
  COMPILATION_TARGETS,
  DASHBOARD_METRICS,
  RECENT_ACTIVITY,
} from "../../models";

export const metadata = {
  title: "Dashboard | PingNative",
};

export default function DashboardPage() {

  const { isAndroid, isDesktop, isIOS, isWeb, isTV, isWearable, isWindows, isIOSMainApp } = os
  return (
    <SafeArea
      top
      bottom
      backgroundColor="#e21111ff"
      bottomBackgroundColor="#000000"
      iconStyle="light"
    >
      <div className="flex flex-col gap-6">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div>
            <h1 className="text-2xl font-bold text-slate-900">PingNative Dashboard</h1>
            <p className="mt-1 text-sm text-slate-600">
              Server-rendered with Next.js App Router while sharing models and native targets.
            </p>
          </div>
          <Link
            href="/"
            className="rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700"
          >
            Open Counter Demo
          </Link>
        </div>

        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
          {DASHBOARD_METRICS.map((metric) => (
            <MetricCard key={metric.id} metric={metric} />
          ))}
        </div>

        <TargetMatrix targets={COMPILATION_TARGETS} />

        <div className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
          <h2 className="text-base font-semibold text-slate-900">Recent Pipeline Activity</h2>
          <ul className="mt-3 divide-y divide-slate-100">
            {RECENT_ACTIVITY.map((item) => (
              <li key={item.id} className="flex items-center justify-between py-2.5 text-sm">
                <span className="text-slate-800">{item.title}</span>
                <span className="text-xs text-slate-500">
                  {item.target} · {item.timestamp}
                </span>
              </li>
            ))}
          </ul>
        </div>
      </div>
    </SafeArea>
  );
}
