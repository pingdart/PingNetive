import { atom, createStore } from "jotai";
function runJotai() { const a = atom(5); const s = createStore(); return s.get(a); }
export default function P() { return <p>{runJotai()}</p>; }
