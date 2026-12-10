import Fuse from "fuse.js"; const f = new Fuse([{ name: "Apple" }, { name: "Banana" }], { keys: ["name"] }); console.log(f.search("App")[0].item.name);
