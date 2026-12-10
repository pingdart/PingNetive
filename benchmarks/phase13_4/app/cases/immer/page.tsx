import { produce } from "immer";
export default function P() { const n = produce({ count: 1 }, (d) => { d.count += 2; }); return <p>{n.count}</p>; }
