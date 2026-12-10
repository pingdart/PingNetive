import { EventEmitter } from "events";
function runEv() { const e = new EventEmitter(); let v = 0; e.on("x", (n: number) => { v += n; }); e.emit("x", 6); return v; }
export default function P() { return <p>{runEv()}</p>; }
