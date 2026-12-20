const assert = require("node:assert/strict");
const test = require("node:test");
const {sheetView} = require("../show/web/magic.js");

test("Fit sheet centers rotated fixtures beyond the old edges",()=>{
 const items=[{x:-12034.5,y:21000,w:80,h:240,angle:90},{x:16000,y:-8800,w:80,h:240,angle:175}];
 const {x,y,scale}=sheetView(items,1280,720,"fit");
 const points=items.flatMap(o=>[-1,1].flatMap(i=>[-1,1].map(j=>{
    const a=o.angle*Math.PI/180,c=Math.cos(a),s=Math.sin(a);
    return [x+scale*(o.x+(o.w+i*o.w*c-j*o.h*s)/2),y+scale*(o.y+(o.h+i*o.w*s+j*o.h*c)/2)]
 })));
 for(const [axis,size] of [[0,1280],[1,720]]){
   const coords=points.map(p=>p[axis]),lo=Math.min(...coords),hi=Math.max(...coords);
   assert.ok(lo>=15.999 && hi<=size-15.999);
   assert.ok(Math.abs(lo+hi-size)<1e-6);
 }
});
test("Fit width starts tall sheets at the top and fixed zoom preserves scale",()=>{
 const items=[{x:-50,y:-180,w:100,h:2200,angle:0}];
 const width=sheetView(items,800,600,"0");
 assert.equal(width.y-180*width.scale,16);
 assert.ok(sheetView(items,800,600,"fit").scale<width.scale);
 assert.equal(sheetView([],800,600,"1.5").scale,1.5);
});

const {magicSelection,inBox}=require("../show/web/magic.js");
test("clicks accumulate, toggle, and start over after a command",()=>{
 let ids=magicSelection([99],[71],false,true);
 ids=magicSelection(ids,[72],true,true);
 assert.deepEqual(ids,[71,72]);
 assert.deepEqual(magicSelection(ids,[71],true,true),[72]);
 assert.deepEqual(magicSelection(ids,[73],false,true),[73]);
 assert.deepEqual(magicSelection(ids,[71,72,73,73],true,false),[71,72,73]);
});
test("selection rectangle intersects fixture edges and skips other rows",()=>{
 const row=[{left:10,right:35,top:10,bottom:50},{left:50,right:75,top:10,bottom:50},{left:10,right:35,top:55,bottom:90}];
 assert.deepEqual(inBox({left:30,right:65,top:25,bottom:32},row),row.slice(0,2));
});
