import { Buffer } from "buffer";
export default function P() { return <p>{Buffer.from("hi").toString("hex")}</p>; }
