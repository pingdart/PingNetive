import { QueryClient } from "@tanstack/react-query";
export default function P() { const qc = new QueryClient(); return <p>{typeof qc.getQueryData}</p>; }
