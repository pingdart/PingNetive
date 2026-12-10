import { klona } from "klona";
export default function P() { return <p>{klona({ a: { b: 9 } }).a.b}</p>; }
