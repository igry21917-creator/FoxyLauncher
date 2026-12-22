import * as T from "three";
import type { BlockState } from "./bridge";

const quarter=Math.PI/2;
const woods=new Set(["oak","spruce","birch","jungle","acacia","dark_oak","mangrove","cherry","pale_oak","bamboo","crimson","warped"]);
function baseTexture(name:string){
  const base=name.replace(/_(stairs|slab)$/,"");
  if(woods.has(base)) return base+"_planks";
  if(base==="quartz"||base==="smooth_quartz") return "quartz_block_side";
  if(base==="smooth_stone") return "smooth_stone_slab";
  if(base==="brick"||base==="mud_brick"||base==="tile"||/_(brick|tile)$/.test(base)) return base+"s";
  if(base==="purpur") return "purpur_block";
  return base;
}

// Local faces are +X, -X, +Y, -Y, +Z, -Z. North is the front.
export function facesFor(key:string){
  function faces(side:string,top=side,bottom=top,front=side,back=side,west=side){
    return [side,west,top,bottom,back,front];
  }
  if(key.endsWith("_log")||key.endsWith("_stem")||key.endsWith("_pillar")) return faces(key,key+"_top");
  if(key.startsWith("wire:")||key.endsWith("_rail")||key==="rail"||key==="rail_corner"||key.endsWith("_rail_on"))
    return faces("empty",key);
  if(key==="chest"||key==="trapped_chest") return faces(key+"_side",key+"_top",key+"_bottom",key+"_front");
  switch(key){
    case "grass_block": return faces("grass_block_side","grass_block_top","dirt");
    case "crafting_table": return faces("crafting_table_side","crafting_table_top","oak_planks","crafting_table_front","crafting_table_side","crafting_table_front");
    case "furnace": case "furnace_on": return faces("furnace_side","furnace_top","furnace_top",key==="furnace"?"furnace_front":"furnace_front_on");
    case "observer": case "observer_on": return faces("observer_side","observer_top","observer_top","observer_front",key==="observer"?"observer_back":"observer_back_on");
    case "piston": case "sticky_piston": return faces("piston_side",key==="piston"?"piston_top":"piston_top_sticky","piston_bottom");
    case "barrel": case "barrel_open": return faces("barrel_side",key==="barrel"?"barrel_top":"barrel_top_open","barrel_bottom");
    case "basalt": return faces("basalt_side","basalt_top");
    case "smooth_stone_slab": return faces("smooth_stone_slab_side","smooth_stone");
    case "hopper": return faces("hopper_outside","hopper_top","hopper_outside");
    case "repeater": case "repeater_on": case "comparator": case "comparator_on":
      return faces("smooth_stone",key,"smooth_stone");
    case "signal_torch": return faces("torch_side","torch_cap");
    case "magma_block": return faces("magma");
    case "water": case "lava": return faces(key+"_still");
    default: return faces(key);
  }
}

export function blockShape({name,properties:p}:BlockState){
  const id=name.slice(name.indexOf(":")+1);
  const facing=p.facing??"north";
  const yaw=["north","west","south","east"].indexOf(facing);
  const rotation=new T.Matrix4().makeRotationY(Math.max(0,yaw)*quarter);
  const top=p.half==="top";
  const powered=p.powered==="true";
  const parts:{key:string;matrix:T.Matrix4;offset:number[]}[]=[];
  // Coordinates in sixteenths of a block, before applying the block state.
  function box(key:string,x=0,y=0,z=0,w=16,h=16,d=16,stretch=false){
    const center=[x+w/2-8,y+h/2-8,z+d/2-8].map(n=>n/16);
    const matrix=new T.Matrix4().makeScale(w/16,h/16,d/16);
    matrix.setPosition(center[0],center[1],center[2]).premultiply(rotation);
    parts.push({key,matrix,offset:[...center,stretch?1:0]});
  }
  const glass=id==="glass"||id.endsWith("_stained_glass")||id.endsWith("glass_pane")||id==="ice"||id==="water";
  let kind=glass?2:id.endsWith("_leaves")?1:0;
  let solid=false;
  if(id.endsWith("_slab")){
    solid=p.type==="double";
    box(baseTexture(id),0,p.type==="top"?8:0,0,16,solid?16:8,16);
  } else if(id.endsWith("_stairs")){
    const key=baseTexture(id), y=top?0:8;
    box(key,0,top?8:0,0,16,8,16);
    const corner=p.shape??"straight", right=corner.endsWith("right");
    if(corner.startsWith("outer")) box(key,right?8:0,y,0,8,8,8);
    else {
      box(key,0,y,0,16,8,8);
      if(corner.startsWith("inner")) box(key,right?8:0,y,8,8,8,8);
    }
  } else if(id.endsWith("_trapdoor")){
    kind=1;
    if(p.open==="true") rotation.multiply(new T.Matrix4().makeRotationX(top?quarter:-quarter));
    box(id,0,top?13:0,0,16,3,16);
  } else if(id==="redstone_wire"){
    kind=1;
    const sides=["north","east","south","west"].map(dir=>p[dir]&&p[dir]!=="none"?"1":"0").join("");
    box("wire:"+sides,0,0,0,16,0.48,16);
  } else if(id==="rail"||id.endsWith("_rail")){
    kind=1;
    const shape=p.shape??"north_south";
    const turn=["south_east","south_west","north_west","north_east"].indexOf(shape);
    rotation.makeRotationY(turn>=0?-turn*quarter:/east|west/.test(shape)?quarter:0);
    box(turn>=0?"rail_corner":id+(powered?"_on":""),0,0,0,16,0.48,16);
  } else if(id==="repeater"||id==="comparator"){
    kind=1;
    rotation.multiply(new T.Matrix4().makeRotationY(Math.PI));
    box(id+(powered?"_on":""),0,0,0,16,2,16);
    if(id==="repeater"){
      const delay=["1","2","3","4"].indexOf(p.delay);
      box("signal_torch",7,2,2,2,5,2,true);
      box("signal_torch",7,2,6+2*Math.max(0,delay),2,5,2,true);
    } else {
      box("signal_torch",4,2,11,2,5,2,true);
      box("signal_torch",10,2,11,2,5,2,true);
    }
  } else if(id==="chest"||id==="trapped_chest"){
    box(id,1,0,1,14,14,14,true);
  } else if(id==="hopper"){
    kind=1;
    box("hopper",0,10,0,16,6,16);
    box("hopper_outside",4,4,4,8,6,8);
    if(p.facing && facing!=="down") box("hopper_outside",6,4,0,4,4,4);
    else box("hopper_outside",6,0,6,4,4,4);
  } else {
    solid=kind===0;
    if(p.axis) rotation.makeRotationZ(p.axis==="x"?quarter:0).multiply(new T.Matrix4().makeRotationX(p.axis==="z"?quarter:0));
    if(id==="barrel"||id==="piston"||id==="sticky_piston"){
      rotation.multiply(new T.Matrix4().makeRotationX(!p.facing||facing==="up"?0:facing==="down"?Math.PI:-quarter));
    }
    if(id==="observer"&&(facing==="up"||facing==="down")) rotation.makeRotationX(facing==="up"?quarter:-quarter);
    if(id==="furnace"&&p.lit==="true") box("furnace_on");
    else if(id==="observer"&&powered) box("observer_on");
    else if(id==="barrel"&&p.open==="true") box("barrel_open");
    else box(id);
  }
  return {kind,solid,parts};
}
