import { XMLParser } from "fast-xml-parser";
function runXml() { const p = new XMLParser(); return p.parse("<root><x>7</x></root>").root.x; }
export default function P() { return <p>{runXml()}</p>; }
