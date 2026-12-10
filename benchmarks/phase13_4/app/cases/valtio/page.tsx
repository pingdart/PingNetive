import { proxy } from "valtio";
export default function P() { const s = proxy({ count: 3 }); return <p>{s.count}</p>; }
