import { line } from "d3-shape";
function runLine() { const l = line(); return l([[0, 0], [10, 10]]); }
export default function P() { return <p>{String(runLine())}</p>; }
