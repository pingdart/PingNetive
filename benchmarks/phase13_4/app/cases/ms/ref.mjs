import { createRequire } from "module"; const req = createRequire("E:/Ravindra Projucts/PingNetive/benchmarks/phase13_4/package.json"); const ms = req("ms"); console.log(String(ms("2 days")));
