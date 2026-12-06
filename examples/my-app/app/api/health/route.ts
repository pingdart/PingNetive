import { NextResponse } from "next/server";
import { COMPILATION_TARGETS, DASHBOARD_METRICS } from "../../../models";

export async function GET() {
  return NextResponse.json({
    ok: true,
    framework: "PingNative",
    metricsCount: DASHBOARD_METRICS.length,
    targets: COMPILATION_TARGETS.map((t) => t.platform),
  });
}
