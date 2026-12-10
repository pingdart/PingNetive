import { nanoid } from "nanoid";
export default function P() { return <p>{nanoid(10).length}</p>; }
