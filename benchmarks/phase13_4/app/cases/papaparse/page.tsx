import Papa from "papaparse";
export default function P() { const r = Papa.parse("a,b\n1,2"); return <p>{(r.data as any)[1][1]}</p>; }
