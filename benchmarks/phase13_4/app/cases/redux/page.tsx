import { createStore } from "redux";
function runRedux() { const s = createStore((st: { v: number } = { v: 1 }, a: { type: string }) => a.type === "INC" ? { v: st.v + 1 } : st); s.dispatch({ type: "INC" }); return s.getState().v; }
export default function P() { return <p>{runRedux()}</p>; }
