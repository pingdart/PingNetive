import queryString from "query-string";
export default function P() { return <p>{queryString.stringify({ a: 1, b: "x" })}</p>; }
