import { isEmail } from "class-validator";
export default function P() { return <p>{String(isEmail("a@b.com"))}</p>; }
