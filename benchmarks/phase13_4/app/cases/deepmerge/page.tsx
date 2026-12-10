import deepmerge from "deepmerge";
export default function P() { const m = deepmerge({ a: 1 }, { b: 2 }); return <p>{(m as any).b}</p>; }
