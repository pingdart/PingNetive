import { createStore, createEvent } from "effector";
function runEff() { const inc = createEvent<number>(); const st = createStore(2).on(inc, (s, n) => s + n); inc(3); return st.getState(); }
export default function P() { return <p>{runEff()}</p>; }
