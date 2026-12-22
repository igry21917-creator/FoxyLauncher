// Source and attribution in THIRD-PARTY/GeoNames.txt.
import { readFileSync, writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";

const cities = readFileSync(process.argv[2], "utf8").trim().split(/\r?\n/)
  .map(line => line.split("\t")).sort((a,b) => Number(b[14]) - Number(a[14]));
const rows = cities.map(c => {
  const names = [c[1], c[2], ...c[3].split(",").filter(s => /\p{Script=Cyrillic}/u.test(s))];
  const aliases = [...new Set(names.map(s => s.toLowerCase()))].join("|");
  return [aliases, c[1], c[8], c[4], c[5], c[17]].join("\t");
});
writeFileSync(new URL("cities.tsv.gz",import.meta.url),gzipSync(rows.join("\n"),{level:9}));
