import mitt from "mitt";
function runMitt() { const m = mitt(); let x = 0; m.on("inc", (v: any) => { x += v; }); m.emit("inc", 4); return x; }
export default function P() { return <p>{runMitt()}</p>; }
