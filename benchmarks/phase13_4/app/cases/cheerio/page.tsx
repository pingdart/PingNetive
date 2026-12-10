import * as cheerio from "cheerio";
export default function P() { const $ = cheerio.load("<p>hello</p>"); return <p>{$("p").text()}</p>; }
