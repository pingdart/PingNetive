import { parse } from "csv-parse/sync";
export default function P() { const r = parse("a,b\n3,4"); return <p>{r[1][0]}</p>; }
