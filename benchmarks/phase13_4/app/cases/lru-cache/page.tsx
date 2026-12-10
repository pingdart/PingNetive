import { LRUCache } from "lru-cache";
function runLru() { const c = new LRUCache<string, number>({ max: 5 }); c.set("k", 11); return c.get("k"); }
export default function P() { return <p>{runLru()}</p>; }
