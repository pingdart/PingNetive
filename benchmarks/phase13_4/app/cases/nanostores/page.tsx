import { atom } from "nanostores";
function runNano() { const a = atom(7); a.set(9); return a.get(); }
export default function P() { return <p>{runNano()}</p>; }
