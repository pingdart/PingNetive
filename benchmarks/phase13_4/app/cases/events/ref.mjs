import { EventEmitter } from "events"; const e = new EventEmitter(); let v = 0; e.on("x", (n) => { v += n; }); e.emit("x", 6); console.log(String(v));
