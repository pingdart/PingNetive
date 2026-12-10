import { proxy } from "valtio"; const s = proxy({ count: 3 }); console.log(String(s.count));
