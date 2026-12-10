import { useBoolean } from "ahooks";
export default function P() { const [state] = useBoolean(true); return <p>{String(state)}</p>; }
