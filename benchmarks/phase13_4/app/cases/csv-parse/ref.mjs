import { parse } from "csv-parse/sync"; console.log(String(parse("a,b\n3,4")[1][0]));
