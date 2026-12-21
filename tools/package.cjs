// Assemble the native installer, then verify all installation modes by hash.
const fs=require("node:fs"), path=require("node:path"), assert=require("node:assert/strict");
const {execFileSync}=require("node:child_process"), {createHash}=require("node:crypto");
const ext=process.platform==="win32"?".exe":"", release="target/release/";
const setup="target/installer/PilotAV-Setup"+ext;
fs.mkdirSync("target/installer",{recursive:true});
const parts=["pilotav-show"+ext,"pilotav-playback"+ext];
if(ext)parts.push("pilotav_camera.dll");
const footer=Buffer.alloc(32);
footer.write("PAVSET02",24);
fs.copyFileSync(release+"pilotav-setup"+ext,setup);
parts.forEach((file,i)=>{
  const bytes=fs.readFileSync(release+file);
  footer.writeBigUInt64LE(BigInt(bytes.length),8*i);
  fs.appendFileSync(setup,bytes);
});
fs.appendFileSync(setup,footer);
const hash=p=>createHash("sha256").update(fs.readFileSync(p)).digest("hex");
for(const mode of ["engine","playback","both"]){
  const dest=fs.mkdtempSync(path.resolve("target/install-"));
  try{
    execFileSync(path.resolve(setup),[mode,dest],{windowsHide:true,env:{...process.env,PATH:""}});
    parts.forEach((file,i)=>{
      const installed=path.join(dest,file);
      if(mode==="both"||mode===(i?"playback":"engine"))assert.equal(hash(installed),hash(release+file));
      else assert.ok(!fs.existsSync(installed));
    });
  }finally{fs.rmSync(dest,{recursive:true,force:true});}
}
console.log("Verified",setup,hash(setup));
