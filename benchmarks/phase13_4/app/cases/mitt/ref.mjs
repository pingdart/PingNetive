import mitt from "mitt"; const m = mitt(); let x = 0; m.on("inc", (v) => { x += v; }); m.emit("inc", 4); console.log(String(x));
