import { observable } from "mobx"; const s = observable({ count: 4 }); console.log(String(s.count));
