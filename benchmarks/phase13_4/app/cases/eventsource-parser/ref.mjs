import { createParser } from "eventsource-parser"; let evt = ""; const p = createParser({ onEvent: (e) => { evt = e.data; } }); p.feed("data: hello\n\n"); console.log(evt);
