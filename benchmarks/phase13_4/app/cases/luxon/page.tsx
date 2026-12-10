import { DateTime } from "luxon";
export default function P() { return <p>{DateTime.fromISO("2026-01-01T00:00:00Z", { zone: "utc" }).plus({ days: 5 }).toISODate()}</p>; }
