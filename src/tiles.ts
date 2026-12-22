// Three 8×8 pixel faces share a single isometric projection.
function voxel(top: string[], front: string[], side: string[], colors: string[]) {
  function face(rows: string[], matrix: string, shade: number) {
    const pixels = rows.map((line, y) => [...line].map((c, x) =>
      `<path fill="${colors[Number(c)]}" d="M${x} ${y}h1.13v1.13H${x}Z"/>`).join("")).join("");
    return `<g transform="matrix(${matrix})"><path fill="${colors[0]}" d="M0 0H8V8H0Z"/>${pixels}<path fill="#081d19" opacity="${shade}" d="M0 0H8V8H0Z"/></g>`;
  }
  return `<svg draggable="false" class="voxel" shape-rendering="crispEdges" viewBox="0 0 66 74" aria-hidden="true">
    ${face(top,"4 2 -4 2 33 1",0)}
    ${face(front,"4 2 0 5 1 17",0.04)}
    ${face(side,"4 -2 0 5 33 33",0.29)}
  </svg>`;
}

export const grass = voxel(
  ["01120211","10111202","20210111","11211002","01021011","21100121","11011201","02102110"],
  ["21211121","12122112","23421232","35243245","44355534","54543454","45345535","53445344"],
  ["11221121","21211212","12421423","53443454","44535435","53544344","45453553","34445434"],
  ["#b6e86f","#88c755","#609f42","#714632","#9c633d","#bd8250"],
);

export const head = voxel(
  ["33443333","43334334","34333333","33334433","43333343","33343333","11211211","12111121"],
  ["12111121","11211112","33344333","33433343","35000053","05600650","00077000","30000003"],
  ["11333443","21334333","33333343","43343433","33003334","33073333","33333443","43333333"],
  ["#ffc394","#ff8140","#ffa153","#5e392b","#794935","#fff5dd","#287659","#c37049"],
);
