import { scaleLinear } from "d3-scale";
function runScale() { const s = scaleLinear().domain([0, 10]).range([0, 100]); return s(5); }
export default function P() { return <p>{runScale()}</p>; }
