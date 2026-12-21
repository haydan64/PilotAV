const {assert:a}=require("./harness.cjs");
async function timeline(edit,index,name,param,length){
  await edit("timeline",{name});
  await edit("track",{index,target:"Group 1"});
  const fx={preset:"Sine",param,frequency:1,high:100,spread:360,order:"Mirror out"};
  await edit("clip",{index,track:0,clip:{start:0,length,offset:0,keys:{},effects:[fx]}});
}
function median(data){
  data.sort((a,b)=>a-b);
  return (data[Math.floor(data.length/2)]+data[Math.floor((data.length-1)/2)])/2;
}
// Drain all three releases per universe. Timestamp at the socket callback.
async function frames(udp,universes,seconds){
  const seq=new Map(),ends=new Map(),gaps=[];
  const deadline=performance.now()+(seconds+30)*1000;
  let last;
  while(ends.size!==universes.length||Math.min(...ends.values())<3){
    a(performance.now()<deadline,"Missing stream termination");
    const {packet:p,at}=await udp.receive(4000),u=p.readUInt16BE(113);
    a(universes.includes(u)&&p.length===638&&p[125]===0);
    if(seq.has(u))a.equal(p[111],(seq.get(u)+1)%256,"Sequence on universe "+u);
    seq.set(u,p[111]);
    if(p[112]&64)ends.set(u,(ends.get(u)||0)+1);
    else{
      a(!ends.has(u));
      if(u===1){if(last!==undefined)gaps.push(at-last);last=at;}
    }
  }
  a(gaps.length>0);
  gaps.sort((a,b)=>a-b);
  console.log("UDP intervals",gaps.length,"mean/p95/max ms",gaps.reduce((x,y)=>x+y)/gaps.length,
    gaps[Math.floor(.95*gaps.length)],gaps.at(-1),"terminations",Object.fromEntries(ends));
}
module.exports={timeline,frames,median};
