import * as cheerio from "cheerio"; const $ = cheerio.load("<p>hello</p>"); console.log($("p").text());
