import useSWR from "swr";
export default function P() { const { isLoading } = useSWR("/api/health"); return <p>{String(isLoading)}</p>; }
