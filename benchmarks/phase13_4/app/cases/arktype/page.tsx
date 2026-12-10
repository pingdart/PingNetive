import { type } from "arktype";
function runArk() { const User = type({ name: "string" }); const out = User({ name: "Ada" }); return !(out instanceof type.errors); }
export default function P() { return <p>{String(runArk())}</p>; }
