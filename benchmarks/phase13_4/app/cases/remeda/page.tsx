import * as R from "remeda";
export default function P() { return <p>{R.chunk(["a","b","c"], 2).length}</p>; }
