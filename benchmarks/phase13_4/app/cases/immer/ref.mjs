import { produce } from "immer"; console.log(String(produce({ count: 1 }, (d) => { d.count += 2; }).count));
