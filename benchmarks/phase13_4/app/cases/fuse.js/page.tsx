import Fuse from "fuse.js";
function runFuse() { const f = new Fuse([{ name: "Apple" }, { name: "Banana" }], { keys: ["name"] }); return f.search("App")[0].item.name; }
export default function P() { return <p>{runFuse()}</p>; }
