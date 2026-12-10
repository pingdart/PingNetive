import { useCounter } from "usehooks-ts";
export default function P() { const { count } = useCounter(3); return <p>{count}</p>; }
