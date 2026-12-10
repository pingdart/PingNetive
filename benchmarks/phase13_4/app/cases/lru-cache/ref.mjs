import { LRUCache } from "lru-cache"; const c = new LRUCache({ max: 5 }); c.set("k", 11); console.log(String(c.get("k")));
