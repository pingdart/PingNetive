import * as v from "valibot";
export default function P() { const S = v.object({ a: v.pipe(v.string(), v.minLength(2)) }); return <p>{String(v.safeParse(S, { a: "ok" }).success)}</p>; }
