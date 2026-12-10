import qs from "qs";
export default function P() { return <p>{qs.stringify({ a: 1, b: "x" })}</p>; }
