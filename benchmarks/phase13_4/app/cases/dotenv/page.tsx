import dotenv from "dotenv";
export default function P() { return <p>{dotenv.parse("PORT=8080").PORT}</p>; }
