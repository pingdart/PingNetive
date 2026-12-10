import { object, string, is } from "superstruct";
export default function P() { const S = object({ a: string() }); return <p>{String(is({ a: "ok" }, S))}</p>; }
