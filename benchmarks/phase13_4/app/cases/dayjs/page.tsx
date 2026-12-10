import dayjs from "dayjs";
export default function P() { return <p>{dayjs("2026-01-01T00:00:00Z").add(5, "day").format("YYYY-MM-DD")}</p>; }
