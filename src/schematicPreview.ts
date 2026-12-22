import * as T from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import type { SchematicPreview } from "./bridge";
import type { BlockAtlas } from "./blockTextures";

function makeBatch(capacity:number,kind:number,map:T.CanvasTexture){
  const geometry=new T.BoxGeometry(1,1,1);
  const offsets=new T.InstancedBufferAttribute(new Float32Array(capacity*3),3);
  const crops=new T.InstancedBufferAttribute(new Float32Array(capacity*4),4);
  geometry.setAttribute("crop",crops);
  geometry.setAttribute("tileOffset",offsets);
  const material=new T.MeshLambertMaterial({
    map,transparent:kind!==0,alphaTest:kind===0?0:0.1,depthWrite:kind!==2,
    side:kind===0?T.FrontSide:T.DoubleSide,
  });
  const cut={value:Infinity};
  material.onBeforeCompile=shader=>{
    shader.uniforms.cut=cut;
    shader.uniforms.tileSize={value:new T.Vector2(16/map.image.width,16/map.image.height)};
    shader.vertexShader=`
      attribute vec3 tileOffset;
      attribute vec4 crop;
      uniform vec2 tileSize;
      uniform float cut;
      varying vec2 faceUv;
    `+shader.vertexShader.replace("#include <uv_vertex>",`
      #include <uv_vertex>
      faceUv=uv;
      float face=dot(abs(normal),vec3(0.,2.,4.))+(normal.x+normal.y+normal.z<0.?1.:0.);
      vec3 size=vec3(length(instanceMatrix[0].xyz),length(instanceMatrix[1].xyz),length(instanceMatrix[2].xyz));
      vec3 p=position*size+crop.xyz;
      vec2 local=normal.x!=0.?vec2(-normal.x*p.z,p.y):
        normal.y!=0.?vec2(p.x,-normal.y*p.z):vec2(normal.z*p.x,p.y);
      vec2 tileUV=crop.w>0.?uv:local+0.5;
      vMapUv=(tileOffset.xy+vec2(face,0.)+clamp(tileUV,0.001,0.999))*tileSize;
    `).replace("#include <project_vertex>",`
      #include <project_vertex>
      if(tileOffset.z>0.0){
        vec3 n=round(normalize(mat3(instanceMatrix)*normal));
        int bit=int(dot(abs(n),vec3(0.,2.,4.))) + (n.x+n.y+n.z<0.?1:0);
        bool exposedTop=n.y>0.5 && instanceMatrix[3].y>=cut;
        if(!exposedTop && (int(tileOffset.z) & (1<<bit))!=0) gl_Position=vec4(2.,2.,2.,1.);
      }
    `);
    shader.fragmentShader="varying vec2 faceUv;\n"+shader.fragmentShader.replace("#include <map_fragment>",`
      #include <map_fragment>
      vec2 edge=min(faceUv,1.0-faceUv);
      diffuseColor.rgb*=mix(0.76,1.0,smoothstep(0.0,0.028,min(edge.x,edge.y)));
    `);
  };
  const mesh=new T.InstancedMesh(geometry,material,capacity);
  mesh.count=0;
  mesh.frustumCulled=false;
  mesh.renderOrder=kind;
  return {mesh,offsets,crops,cut,ends:[] as number[]};
}

export function showModel(host:HTMLElement, preview:SchematicPreview,atlas:BlockAtlas) {
  const {size:[w,h,d],cells,palette}=preview;
  const canvas=host.querySelector("canvas")!;
  const slider=host.querySelector("input")!;
  const layer=host.querySelector("output")!;
  const renderer=new T.WebGLRenderer({canvas,antialias:true,alpha:true});
  renderer.setPixelRatio(Math.min(devicePixelRatio,1.5));
  const scene=new T.Scene();
  const span=Math.hypot(w,h,d)*1.07;
  const camera=new T.OrthographicCamera(-1,1,1,-1,0.1,span*10);
  camera.position.set(1,0.78,1.25).normalize().multiplyScalar(span*2);
  const controls=new OrbitControls(camera,canvas);
  controls.minZoom=0.35;
  controls.maxZoom=50;
  controls.update();
  controls.saveState();
  const sun=new T.DirectionalLight(0xfff5de,2.35);
  sun.position.set(5,9,2);
  scene.add(sun,new T.HemisphereLight(0xf4ffff,0xa7bbcd,1.65));
  const grid=new T.GridHelper(Math.max(w,d)*1.3,20,0x60bca7,0x284743);
  grid.position.y=-h/2-0.05;
  scene.add(grid);
  const map=new T.CanvasTexture(atlas.canvas);
  map.magFilter=map.minFilter=T.NearestFilter;
  map.colorSpace=T.SRGBColorSpace;
  map.generateMipmaps=false;
  // Cutout foliage writes depth. Blended windows are drawn last over the interior.
  const {shapes}=atlas;
  const masks=new Uint8Array(cells.length);
  const sizes=[0,0,0];
  const interior=Array.from({length:h},()=>[] as number[]);
  const strides=[1,-1,w*d,-w*d,w,-w];
  for(let i=0;i<cells.length;i++){
    const id=cells[i];
    if(!id) continue;
    const {kind,solid,parts}=shapes[id];
    if(!solid && kind!==2){
      sizes[kind]+=parts.length;
      continue;
    }
    const x=i%w,z=Math.floor(i/w)%d;
    for(let face=0;face<6;face++){
      if((face===0&&x===w-1)||(face===1&&!x)||(face===4&&z===d-1)||(face===5&&!z)) continue;
      const other=cells[i+strides[face]];
      if(other && (shapes[other].solid || (kind===2 && palette[id].name===palette[other].name))) masks[i]|=1<<face;
    }
    if(kind===0 && masks[i]===63) interior[Math.floor(i/(w*d))].push(i);
    else sizes[kind]++;
  }
  const batches=sizes.map((size,kind)=>makeBatch(size,kind,map));
  // Only the current cut needs the otherwise fully enclosed blocks.
  const cap=makeBatch(Math.max(...interior.map(row=>row.length)),0,map);
  scene.add(cap.mesh);
  const matrix=new T.Matrix4();
  function put({mesh,offsets,crops}:ReturnType<typeof makeBatch>,i:number){
    for(const part of shapes[cells[i]].parts){
      const [u,v]=atlas.tiles.get(part.key)??[0,0];
      offsets.setXYZ(mesh.count,u/16,(atlas.canvas.height-v)/16-1,masks[i]);
      crops.set(part.offset,mesh.count*4);
      matrix.makeTranslation(i%w-(w-1)/2,Math.floor(i/(w*d))-(h-1)/2,Math.floor(i/w)%d-(d-1)/2);
      mesh.setMatrixAt(mesh.count++,matrix.multiply(part.matrix));
    }
  }
  for(let y=0;y<h;y++){
    for(let i=y*w*d;i<(y+1)*w*d;i++){
      const id=cells[i];
      if(id && !(shapes[id].solid && masks[i]===63)) put(batches[shapes[id].kind],i);
    }
    for(const batch of batches) batch.ends.push(batch.mesh.count);
  }
  for(const {mesh} of batches) if(mesh.count) scene.add(mesh);
  const draw=()=>renderer.render(scene,camera);
  const resize=new ResizeObserver(()=>{
    const {clientWidth:width,clientHeight:height}=canvas;
    if(!width || !height) return;
    const scale=span/Math.min(width,height)/2;
    camera.right=width*scale;
    camera.left=-camera.right;
    camera.top=height*scale;
    camera.bottom=-camera.top;
    camera.updateProjectionMatrix();
    renderer.setSize(width,height,false);
    draw();
  });
  resize.observe(canvas);
  controls.addEventListener("change",draw);
  slider.max=String(h);
  slider.value=String(h);
  slider.disabled=h===1;
  function slice(){
    const y=Number(slider.value)-1;
    for(const {mesh,ends,cut} of batches){
      mesh.count=ends[y];
      cut.value=y-(h-1)/2;
    }
    cap.cut.value=y-(h-1)/2;
    cap.mesh.count=0;
    for(const i of interior[y]) put(cap,i);
    cap.mesh.instanceMatrix.needsUpdate=cap.offsets.needsUpdate=cap.crops.needsUpdate=true;
    layer.textContent=slider.value+" / "+h;
    draw();
  }
  slider.oninput=slice;
  host.querySelector("button")!.onclick=()=>{
    controls.reset();
    slider.value=String(h);
    slice();
  };
  slice();
  return ()=>{
    resize.disconnect();
    controls.dispose();
    grid.dispose();
    for(const {mesh} of [...batches,cap]){
      mesh.dispose();
      mesh.geometry.dispose();
      mesh.material.dispose();
    }
    map.dispose();
    renderer.dispose();
    renderer.forceContextLoss();
  };
}
