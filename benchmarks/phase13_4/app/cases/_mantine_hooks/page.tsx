import { clamp } from "@mantine/hooks";
export default function P() { return <p>{clamp(15, 0, 10)}</p>; }
