import { addProp } from "rambda";
export default function P() { return <p>{(addProp("b", 2, { a: 1 }) as any).b}</p>; }
