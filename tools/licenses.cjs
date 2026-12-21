const {execFileSync}=require("node:child_process"), fs=require("node:fs");
const approved=new Set([
    "Zlib OR Apache-2.0 OR MIT", "(Apache-2.0 OR MIT) AND BSD-3-Clause",
    "ISC", "BSD-3-Clause",
    "BSD-2-Clause OR Apache-2.0 OR MIT", "MIT", "Apache-2.0", "MIT OR Apache-2.0", "Apache-2.0 OR MIT",
    "Apache-2.0 OR BSL-1.0", "MIT AND BSD-3-Clause", "MIT/Apache-2.0",
    "MIT OR Apache-2.0 OR LGPL-2.1-or-later", "Unlicense OR MIT",
    "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT",
    "(MIT OR Apache-2.0) AND Unicode-3.0",
    "Zlib","CC0-1.0 OR MIT-0 OR Apache-2.0",
]);
const graph=JSON.parse(execFileSync("cargo",["metadata","--locked","--format-version","1"],{maxBuffer:64*1024*1024}));
const rows=["Package | Version | Declared license","---|---|---"];
const external=graph.packages.filter(p=>!graph.workspace_members.includes(p.id));
for(const p of external.sort((a,b)=>a.name===b.name?(a.version<b.version?-1:1):a.name<b.name?-1:1)){
  if(!approved.has(p.license) && !(/^symphonia(-|$)/.test(p.name) && p.version==="0.5.5" && p.license==="MPL-2.0"))
    throw Error("Review "+p.name+" "+p.license);
  rows.push([p.name,p.version,p.license].join(" | "));
}
const file="docs/dependencies.md", text=rows.join("\n")+"\n";
if(process.argv.includes("--write"))fs.writeFileSync(file,text);
else if(fs.readFileSync(file,"utf8").replaceAll("\r\n","\n")!==text)throw Error("Review dependency changes before running node tools/licenses.cjs --write");
console.log(external.length,"dependency declarations checked");
