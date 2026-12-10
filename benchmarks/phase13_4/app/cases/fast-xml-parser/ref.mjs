import { XMLParser } from "fast-xml-parser"; const p = new XMLParser(); console.log(String(p.parse("<root><x>7</x></root>").root.x));
