import { observable } from "mobx";
export default function P() { const s = observable({ count: 4 }); return <p>{s.count}</p>; }
