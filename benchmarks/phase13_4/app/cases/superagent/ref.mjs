import { createRequire } from "module"; const req = createRequire("E:/Ravindra Projucts/PingNetive/benchmarks/phase13_4/package.json"); const s = req("superagent"); console.log(typeof s.get);
