import { useCounter } from "@uidotdev/usehooks";
export default function P() { const [count] = useCounter(5); return <p>{count}</p>; }
