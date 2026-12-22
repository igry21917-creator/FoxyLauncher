import {blockShape,facesFor} from "./blockShapes";
import type { BlockState } from "./bridge";

const colors: [RegExp, string][] = [
  [/leaves|grass|moss|vine|bamboo|fern|green|cactus/, "#659648"],
  [/water|blue|lapis/, "#518add"], [/lava|orange|pumpkin/, "#ef8438"],
  [/redstone|red_|poppy|crimson|tnt/, "#bc4141"], [/cherry|pink/, "#f0a6af"],
  [/copper|terracotta|^bricks|brick_slab|acacia/, "#b36545"],
  [/snow|quartz|white|calcite|iron_block/, "#edece6"],
  [/glass|ice|diamond|prismarine|cyan|warped/, "#72cecf"],
  [/gold|yellow|torch|lantern|glowstone|honey/, "#efc654"],
  [/end_stone|sand|birch/, "#ded09e"],
  [/black|obsidian|coal/, "#393143"], [/deepslate|anvil|hopper|basalt/, "#51545d"],
  [/nether|mangrove/, "#853f39"], [/purple|amethyst|purpur/, "#ae84cd"],
  [/dark_oak|spruce|dirt|mud|log|soul/, "#805834"],
  [/oak|planks|wood|chest|barrel|fence|jungle|crafting/, "#c4995a"],
  [/stone|gravel|andesite|cobble|gray/, "#93989b"],
];

function blockColor(id:string) {
  const name=id.slice(id.indexOf(":")+1);
  return colors.find(([pattern])=>pattern.test(name))?.[1] ?? "#a7aca4";
}

const dyes:Record<string,string>={
  white:"#e4e7e5",orange:"#e87919",magenta:"#bd45b5",light_blue:"#42aedb",
  yellow:"#efbb21",lime:"#79ba20",pink:"#e88ca8",gray:"#41464a",
  light_gray:"#969692",cyan:"#168589",purple:"#8033b1",blue:"#374198",
  brown:"#80532f",green:"#537320",red:"#a62b24",black:"#222228",
};

function fallback(ctx:CanvasRenderingContext2D,name:string){
  const dye=name.replace(/_(?:stained_glass|wool|concrete|terracotta)$/,"");
  const base=Object.hasOwn(dyes,dye)?dyes[dye]:blockColor(name);
  const planks=name.endsWith("_planks"),bricks=name.endsWith("_bricks")||name==="bricks";
  const wool=name.endsWith("_wool"),leaves=name.endsWith("_leaves"),glass=name.endsWith("glass");
  const side=name==="grass_block_side";
  let seed=123;
  for(const c of name) seed=Math.imul(seed,31)+c.charCodeAt(0)|0;
  const random=()=>((seed=Math.imul(seed,1664525)+1013904223|0)>>>0)/4294967296;
  for(let x=0;x<16;x++){
    const grass=2+Math.floor(random()*3);
    for(let y=0;y<16;y++){
      if(leaves && random()<0.21) continue;
      let shade=(random()-0.5)*(leaves?0.65:0.28);
      if(planks){
        if(y%4===3) shade-=0.25;
        if(y%4===0) shade+=0.12;
        if((x+Math.floor(y/4)*5)%16===0) shade-=0.23;
        if((x===5&&y===5)||(x===11&&y===13)) shade-=0.36;
      } else if(bricks){
        const seam=(x+Math.floor(y/4)*4)%8===0;
        if(y%4===3||seam) shade-=0.38;
        else if(y%4===0) shade+=0.15;
      } else if(wool) shade+=((x+y)%2?0.06:-0.06);
      else if(name.includes("cobblestone")){
        if((x+Math.floor(y/4)*2)%5===0||y%4===0) shade-=0.32;
      }
      const frame=x===0||x===15||y===0||y===15;
      const shine=(x+y===6||x+y===8||x+y===23)&&!frame;
      ctx.fillStyle=side&&y>=grass?"#896043":glass&&shine?"#eaffff":base;
      ctx.globalAlpha=glass?(frame?0.86:shine?0.68:0.15):name==="ice"?0.56:1;
      ctx.fillRect(x,y,1,1);
      ctx.globalAlpha*=Math.abs(shade);
      ctx.fillStyle=shade>0?"white":"black";
      ctx.fillRect(x,y,1,1);
    }
  }
  ctx.globalAlpha=1;
}

function chest(ctx:CanvasRenderingContext2D,key:string,img?:HTMLImageElement){
  const front=key.endsWith("_front");
  if(img){
    // The entity unwrap stores the lid and body upside down in separate strips.
    ctx.save();
    ctx.translate(0,16);
    ctx.scale(1,-1);
    if(key.endsWith("_top")||key.endsWith("_bottom")){
      ctx.drawImage(img, key.endsWith("_top")?28:14,key.endsWith("_top")?0:19,14,14,0,0,16,16);
    } else {
      const x=front?42:0;
      ctx.drawImage(img,x,33,14,10,0,0,16,11);
      ctx.drawImage(img,x,14,14,5,0,11,16,5);
      if(front) ctx.drawImage(img,3,1,2,4,7,8,2,5);
    }
    ctx.restore();
    return;
  }
  ctx.fillStyle="#402911"; ctx.fillRect(0,0,16,16);
  ctx.fillStyle="#ba7624"; ctx.fillRect(1,1,14,14);
  ctx.fillStyle="#dd9836"; ctx.fillRect(1,1,14,2);
  if(!key.endsWith("_top")&&!key.endsWith("_bottom")){
    ctx.fillStyle="#321d0c";ctx.fillRect(0,5,16,1);
    if(front){ctx.fillStyle="#dbdede";ctx.fillRect(7,3,2,5);}
  }
}

function wire(ctx:CanvasRenderingContext2D,key:string,images:Map<string,HTMLImageElement>){
  const dot=images.get("redstone_dust_dot"),line=images.get("redstone_dust_line0");
  const directions=key.slice(5);
  if(dot) ctx.drawImage(dot,0,0,16,16,0,0,16,16);
  else ctx.fillRect(6,6,4,4);
  for(let i=0;i<4;i++){
    if(directions[i]!=="1") continue;
    ctx.save();
    ctx.translate(8,8);ctx.rotate(i*Math.PI/2);ctx.translate(-8,-8);
    if(line) ctx.drawImage(line,0,0,16,8,0,0,16,8);
    else ctx.fillRect(7,0,2,8);
    ctx.restore();
  }
  ctx.globalCompositeOperation="source-in";
  ctx.fillStyle="#dc1c1c";ctx.fillRect(0,0,16,16);
  ctx.globalCompositeOperation="source-over";
}

function drawTile(ctx:CanvasRenderingContext2D,key:string,images:Map<string,HTMLImageElement>){
  ctx.clearRect(0,0,16,16);
  if(key==="empty") return;
  if(key.startsWith("wire:")) return wire(ctx,key,images);
  if(/^(trapped_)?chest_(front|side|top|bottom)$/.test(key))
    return chest(ctx,key,images.get(key.startsWith("trapped")?"trapped_chest":"chest"));
  if(key==="torch_side"||key==="torch_cap"){
    ctx.fillStyle="#ff3422";ctx.fillRect(0,0,16,16);
    if(key==="torch_side"){ctx.fillStyle="#904825";ctx.fillRect(0,6,16,10);}
    else {ctx.fillStyle="#ffb25a";ctx.fillRect(3,3,10,10);}
    return;
  }
  const image=images.get(key);
  if(!image){
    if(/(^|_)rail($|_)/.test(key)){
      ctx.fillStyle="#945c30";for(let z=1;z<16;z+=4) ctx.fillRect(0,z,16,2);
      ctx.fillStyle="#c2c2c2";for(const x of [2,12]) ctx.fillRect(x,0,2,16);
    } else if(key.endsWith("_trapdoor")){
      fallback(ctx,key.replace("_trapdoor","_planks"));
      for(const x of [3,9]) for(const y of [3,9]) ctx.clearRect(x,y,4,4);
    } else if(key==="hopper_top"){
      fallback(ctx,key); ctx.clearRect(2,2,12,12);
    } else if(/^(repeater|comparator)/.test(key)){
      fallback(ctx,"smooth_stone");ctx.fillStyle="#af1a16";ctx.fillRect(7,2,2,12);
      ctx.fillRect(4,10,8,2);
    } else fallback(ctx,key);
    return;
  }
  // Read frame zero, never scale the full animation strip into a tile.
  ctx.drawImage(image,0,0,16,16,0,0,16,16);
  if(key==="grass_block_top"||key.endsWith("_leaves")||key==="grass_block_side"||key==="water_still"){
    const pixels=ctx.getImageData(0,0,16,16);
    const p=pixels.data;
    for(let j=0;j<p.length;j+=4){
      if(key==="water_still"){p[j]*=0.28;p[j+1]*=0.52;p[j+3]*=0.72;continue;}
      if(key==="grass_block_side" && (j>=16*6*4 || Math.abs(p[j]-p[j+2])>12)) continue;
      if(Math.abs(p[j]-p[j+1])<12){
        p[j]*=0.59;p[j+1]*=0.98;p[j+2]*=0.38;
      }
    }
    ctx.putImageData(pixels,0,0);
  }
}

const itemIcons=new Map([["redstone_wire","item_redstone"],["repeater","item_repeater"],["comparator","item_comparator"],["hopper","item_hopper"]]);

// Project the front, west and top faces into a 32 px inventory sprite.
function drawBlockIcon(ctx:CanvasRenderingContext2D,atlas:HTMLCanvasElement,tiles:Map<string,[number,number]>,name:string){
  const properties=name.endsWith("_stairs")?{facing:"south"}:{facing:"north"};
  for(const part of blockShape({name,properties}).parts){
    const [u,v]=tiles.get(part.key)!;
    const m=part.matrix.elements;
    const w=Math.abs(m[0])*16,h=Math.abs(m[5])*16,d=Math.abs(m[10])*16;
    const x=8+m[12]*16-w/2,y=8+m[13]*16-h/2,z=8+m[14]*16-d/2;
    const left=16-x+z,base=32-y-h-(x+z)/2;
    const stretch=part.offset[3];
    ctx.save();
    ctx.globalAlpha=0.9;
    ctx.setTransform(1,0.5,0,1,left-w,base-w/2);
    ctx.drawImage(atlas,u+80,v+(stretch?0:16-y-h),stretch?16:w,stretch?16:h,0,0,w,h);
    ctx.globalAlpha=0.74;
    ctx.setTransform(1,-0.5,0,1,left,base);
    ctx.drawImage(atlas,u+16,v+(stretch?0:16-y-h),stretch?16:d,stretch?16:h,0,0,d,h);
    ctx.globalAlpha=1;
    ctx.setTransform(-1,-0.5,1,-0.5,left,base);
    ctx.drawImage(atlas,u+32,v,stretch?16:w,stretch?16:d,0,0,w,d);
    ctx.restore();
  }
}

export async function makeAtlas(ids:string[],palette:BlockState[],load:(ids:string[])=>Promise<Record<string,string>>){
  const shapes=palette.map(blockShape);
  const keys=new Set([""]);
  const inventory=new Map<string,string>();
  for(const name of ids){
    const key=blockShape({name,properties:{}}).parts[0].key;
    inventory.set(name,key);
    keys.add(key);
  }
  for(const shape of shapes) for(const part of shape.parts) if(keys.size<8192) keys.add(part.key);
  const sources=new Set<string>();
  for(const key of keys){
    if(key.startsWith("wire:")){
      sources.add("redstone_dust_dot");sources.add("redstone_dust_line0");
    } else if(key==="chest"||key==="trapped_chest") sources.add(key);
    else if(key && key!=="signal_torch") for(const face of facesFor(key)) if(face!=="empty") sources.add(face);
  }
  for(const [name,item] of itemIcons) if(inventory.has("minecraft:"+name)) sources.add(item);
  const images=new Map<string,HTMLImageElement>();
  const paths=Array.from(sources,key=>"minecraft:"+key);
  for(let i=0;i<paths.length;i+=4096){
    const encoded=await load(paths.slice(i,i+4096)).catch(()=>({}));
    await Promise.all(Object.entries(encoded).map(async ([key,png])=>{
      const image=new Image();
      image.src="data:image/png;base64,"+png;
      try { await image.decode();images.set(key,image); } catch { /* Use fallback. */ }
    }));
  }
  const canvas=document.createElement("canvas");
  const columns=Math.ceil(Math.sqrt(keys.size/6));
  canvas.width=columns*96;
  canvas.height=Math.ceil(keys.size/columns)*16;
  const ctx=canvas.getContext("2d")!;
  ctx.imageSmoothingEnabled=false;
  const tiles=new Map<string,[number,number]>();
  const icons=new Map<string,string>();
  const tile=document.createElement("canvas");
  tile.width=tile.height=16;
  const brush=tile.getContext("2d")!;
  brush.imageSmoothingEnabled=false;
  const cache=new Map<string,[number,number]>();
  for(const key of keys){
    const x=tiles.size%columns*96,y=Math.floor(tiles.size/columns)*16;
    tiles.set(key,[x,y]);
    for(const [face,texture] of facesFor(key).entries()){
      const dx=x+face*16;
      const prev=cache.get(texture);
      if(prev) ctx.drawImage(canvas,prev[0],prev[1],16,16,dx,y,16,16);
      else {
        drawTile(brush,texture,images);
        ctx.drawImage(tile,dx,y);
        cache.set(texture,[dx,y]);
      }
    }
  }
  const sprite=document.createElement("canvas");
  sprite.width=sprite.height=32;
  const icon=sprite.getContext("2d")!;
  icon.imageSmoothingEnabled=false;
  for(const [id,key] of inventory){
    const name=id.slice(id.indexOf(":")+1);
    const item=images.get(itemIcons.get(name)??"");
    const [x,y]=tiles.get(key)!;
    icon.clearRect(0,0,32,32);
    if(item) icon.drawImage(item,0,0,16,16,0,0,32,32);
    else if(name.endsWith("_trapdoor")||name.endsWith("rail")||itemIcons.has(name)||name==="barrel"||name.endsWith("piston"))
      icon.drawImage(canvas,x+32,y,16,16,0,0,32,32);
    else drawBlockIcon(icon,canvas,tiles,name);
    icons.set(id,sprite.toDataURL());
  }
  return {canvas,tiles,icons,shapes};
}

export type BlockAtlas=Awaited<ReturnType<typeof makeAtlas>>;
