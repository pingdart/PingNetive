import { Store } from "@tanstack/store";
function runTs() { const s = new Store(4); s.setState((p) => p + 3); return s.state; }
export default function P() { return <p>{runTs()}</p>; }
