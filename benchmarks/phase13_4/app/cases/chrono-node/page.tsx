import * as chrono from "chrono-node";
export default function P() { return <p>{chrono.parseDate("2026-05-10")?.getUTCFullYear()}</p>; }
