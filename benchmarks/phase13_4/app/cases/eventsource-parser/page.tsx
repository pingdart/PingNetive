import { createParser } from "eventsource-parser";
function testSse() { let evt = ""; const p = createParser({ onEvent: (e) => { evt = e.data; } }); p.feed("data: hello\n\n"); return evt; }
export default function P() { return <p>{testSse()}</p>; }
