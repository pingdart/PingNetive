import { createRequire } from "module"; const req = createRequire("E:/Ravindra Projucts/PingNetive/benchmarks/phase13_4/package.json"); const debug = req("debug"); console.log(typeof debug("app"));
