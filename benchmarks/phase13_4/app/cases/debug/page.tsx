import debug from "debug";
export default function P() { const d = debug("app"); return <p>{typeof d}</p>; }
