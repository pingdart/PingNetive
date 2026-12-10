import pLimit from "p-limit";
export default function P() { const l = pLimit(2); return <p>{typeof l}</p>; }
