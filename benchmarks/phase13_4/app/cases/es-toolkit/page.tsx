import { chunk } from "es-toolkit";
export default function P() { return <p>{chunk(["a","b","c"], 2).length}</p>; }
