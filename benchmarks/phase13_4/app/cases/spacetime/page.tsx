import spacetime from "spacetime";
export default function P() { return <p>{spacetime("2026-01-01", "UTC").add(5, "days").format("iso-short")}</p>; }
