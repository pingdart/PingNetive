import path from "path-browserify";
export default function P() { return <p>{path.join("/a", "b", "../c")}</p>; }
