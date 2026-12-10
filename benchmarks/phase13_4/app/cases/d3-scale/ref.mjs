import { scaleLinear } from "d3-scale"; const s = scaleLinear().domain([0, 10]).range([0, 100]); console.log(String(s(5)));
