const test=require("node:test");
const assert=require("node:assert/strict");
const {brushLibrary,brushClip}=require("../show/web/brush.js");
const settings={low:10,high:85,phase:0,spread:0,frequency:1,param:"intensity",tool:"effect"};
test("all presets make editable chronological bounded keys",()=>{
 for(const tool of ["key","effect"]){
  for(const preset of tool==="key"?Object.keys(brushLibrary.key):brushLibrary.effect){
   const clip=brushClip(2,3.4,{...settings,preset,tool,phase:-90,spread:360});
   for(const list of Object.values(clip.keys)){
    assert.equal(list[0].time,0);
    assert.equal(list.at(-1).time,tool==="key"?3.4:4.4);
    list.forEach((k,i)=>{
      assert.ok(!i||k.time>list[i-1].time);
      assert.ok(k.value>=10&&k.value<=85)
    })
   }
  }
 }
});
test("strobe is one cycle per second, with held edges",()=>{
 const keys=brushClip(0,1,{...settings,preset:"Strobe"}).keys.intensity;
 assert.deepEqual(keys.map(k=>[k.time,k.value,k.curve]),[[0,85,"Hold"],[.5,10,"Hold"],[1,85,"Hold"]]);
});
test("invalid levels and excessive samples are rejected",()=>{
 assert.throws(()=>brushClip(0,1,{...settings,low:110,preset:"Pulse"}));
 assert.throws(()=>brushClip(0,600,{...settings,frequency:10,preset:"Sine"}))
});
