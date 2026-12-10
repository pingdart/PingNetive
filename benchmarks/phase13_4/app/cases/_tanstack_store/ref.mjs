import { Store } from "@tanstack/store"; const s = new Store(4); s.setState((p) => p + 3); console.log(String(s.state));
