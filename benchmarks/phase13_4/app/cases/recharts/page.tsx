import { LineChart, Line } from "recharts";
export default function P() { return <LineChart width={200} height={100} data={[{ x: 1, y: 2 }]}><Line dataKey="y" /></LineChart>; }
