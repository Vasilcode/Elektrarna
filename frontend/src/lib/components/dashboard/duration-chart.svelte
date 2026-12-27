<script lang="ts">
 import type {DurationCurve,DurationPoint} from '#lib/types/energy.js';
 import {ChartCore,Svg,Axis,Grid} from 'layerchart/svg';
 import {metricLabel,decimalLabel} from '#lib/charts/daily.js';
 let {result}:{result:DurationCurve}=$props();
 let series=$derived(result.series??[]);
 let data=$derived(series.flatMap(s=>s.points.map(p=>({percent:Number(p.percent),power:Number(p.powerKw)}))));
 let maximum=$derived(Math.max(0,...data.map(p=>p.power)));
 let ceiling=$derived(maximum>0?maximum*1.08:1);
 let thresholdKw=$derived(series[0]?Number(series[0].threshold.powerKw):NaN);
 let showThreshold=$derived(Number.isFinite(thresholdKw)&&thresholdKw<=ceiling);
 let directionLabel=(d:'import'|'export')=>d==='import'?'Iz omrežja':'V omrežje';
 let color=(d:'import'|'export')=>d==='import'?'var(--data-import)':'var(--data-export)';
 let pickPoints=$derived((series.reduce<DurationPoint[]>((best,s)=>s.points.length>best.length?s.points:best,[])));
 let selected=$state<number|null>(null);
 let active=$derived(selected===null||!pickPoints.length?null:pickPoints[Math.min(selected,pickPoints.length-1)]??null);
 let activeByDirection=$derived.by(()=>{
  const out=new Map<'import'|'export',DurationPoint|null>();
  for(const s of series){
   if(!active){out.set(s.direction,null);continue;}
   out.set(s.direction,s.points.find(p=>p.percent===active!.percent)??s.points.reduce<DurationPoint|null>((best,p)=>!best||Math.abs(Number(p.percent)-Number(active!.percent))<Math.abs(Number(best.percent)-Number(active!.percent))?p:best,null));
  }
  return out;
 });
 let spoken=$derived(active?`${metricLabel(active.percent,2)} % pokritega časa. ${series.map(s=>{const p=activeByDirection.get(s.direction);return `${directionLabel(s.direction)}: ${p?metricLabel(p.powerKw,6):'—'} kW, trajanje ${p?metricLabel(p.hours):'—'} h`;}).join('. ')}.`:(pickPoints.length?'Izberite točko na krivulji za natančne vrednosti.':'Ni podatkov za krivuljo.'));
 let padding={top:15,right:22,bottom:52,left:62};
 let scrubPointer:number|null=null;
 $effect(()=>{void result;selected=null;scrubPointer=null;});
 function pointAt(event:PointerEvent,clamp=false){
  const bounds=event.currentTarget instanceof HTMLElement?event.currentTarget.getBoundingClientRect():null;
  if(!bounds||bounds.width<=padding.left+padding.right||!pickPoints.length)return;
  let fraction=(event.clientX-bounds.left-padding.left)/(bounds.width-padding.left-padding.right);
  if(clamp)fraction=Math.min(1,Math.max(0,fraction));
  else if(fraction<0||fraction>1)return;
  selected=Math.min(pickPoints.length-1,Math.round(fraction*(pickPoints.length-1)));
 }
 function pointerDown(event:PointerEvent){pointAt(event);if(event.pointerType!=='mouse'&&event.isPrimary){scrubPointer=event.pointerId;const target=event.currentTarget;if(target instanceof HTMLElement){try{target.setPointerCapture(event.pointerId);}catch{}}}}
 function pointerMove(event:PointerEvent){if(event.pointerType==='touch'){if(scrubPointer===event.pointerId)pointAt(event,true);return;}pointAt(event,scrubPointer===event.pointerId);}
 function pointerEnd(event:PointerEvent){if(scrubPointer===event.pointerId)scrubPointer=null;}
 function sliderKeydown(event:KeyboardEvent){
  if(!pickPoints.length)return;
  const current=selected??0,last=pickPoints.length-1;let next:number|null=null;
  if(event.key==='Home')next=0;else if(event.key==='End')next=last;
  else if(event.key==='PageUp')next=current+Math.max(1,Math.round(pickPoints.length/10));
  else if(event.key==='PageDown')next=current-Math.max(1,Math.round(pickPoints.length/10));
  else if(event.key==='ArrowRight')next=current+1;else if(event.key==='ArrowLeft')next=current-1;
  if(next===null)return;event.preventDefault();selected=Math.min(last,Math.max(0,next));
 }
 function path(points:DurationPoint[],x:(v:number)=>number,y:(v:number)=>number){
  if(!points.length)return '';
  return `M${x(0)},${y(Number(points[0].powerKw))}`+points.map((p,i)=>`${i?'V'+y(Number(p.powerKw)):''}H${x(Number(p.percent))}`).join('');
 }
</script>
<div class="duration-chart">
 <div class="legend" aria-label="Legenda krivulje">
  {#each series as s}<span><i class:export={s.direction==='export'}></i>{directionLabel(s.direction)}</span>{/each}
  {#if showThreshold}<span><i class="threshold"></i>Analitični prag {decimalLabel(series[0].threshold.powerKw)} kW</span>{/if}
  <small>Navpična os: povprečna moč (kW)</small>
 </div>
 {#if data.length}
  <div class="chart" role="img" aria-label="Krivulji trajanja moči. Navpična os prikazuje povprečno moč v kilovatih, vodoravna delež pokritega časa v odstotkih. Izberite točko z drsnikom ali dotikom za natančne vrednosti." onpointermove={pointerMove} onpointerdown={pointerDown} onpointerup={pointerEnd} onpointercancel={pointerEnd} onlostpointercapture={pointerEnd}>
   <ChartCore {data} x="percent" y="power" xDomain={[0,100]} yDomain={[0,ceiling]} xNice={false} yNice={false} height={320} {padding} motion="none" tooltipContext={false}>
    {#snippet children({context})}
     {@const x=(v:number)=>Number(context.xScale(v))}{@const y=(v:number)=>Number(context.yScale(v))}
     <Svg>
      <Grid y={{stroke:'var(--border)',strokeWidth:0.6}}/>
      {#each series as s}
       <path d={path(s.points,x,y)} stroke={color(s.direction)} stroke-dasharray={s.direction==='export'?'5 4':undefined} stroke-width="2" fill="none"/>
      {/each}
      {#if showThreshold}<line x1={x(0)} x2={x(100)} y1={y(thresholdKw)} y2={y(thresholdKw)} stroke="var(--muted-foreground)" stroke-dasharray="3 4" stroke-width="1.2"><title>Analitični prag {series[0].threshold.powerKw} kW</title></line>{/if}
      {#if active}
       {@const px=x(Number(active.percent))}
       <line x1={px} x2={px} y1={y(0)} y2={y(ceiling)} stroke="var(--foreground)" stroke-width="1" stroke-dasharray="3 4"/>
       {#each series as s}{@const p=activeByDirection.get(s.direction)}{#if p}<circle cx={px} cy={y(Number(p.powerKw))} r="4" fill={color(s.direction)} stroke="var(--background)" stroke-width="2"><title>{directionLabel(s.direction)}: {metricLabel(p.powerKw,6)} kW pri {metricLabel(p.percent,2)} %</title></circle>{/if}{/each}
      {/if}
      <Axis placement="left" ticks={5} format={n=>new Intl.NumberFormat('sl-SI',{maximumFractionDigits:2}).format(n)} tickMarks={false} tickLabelProps={{stroke:'none',strokeWidth:0,fontSize:14}}/>
      <Axis placement="bottom" ticks={[0,25,50,75,100]} format={n=>`${n} %`} tickMarks={false} tickLabelProps={{stroke:'none',strokeWidth:0,fontSize:14}}/>
     </Svg>
    {/snippet}
   </ChartCore>
  </div>
  <div class="interval-selection">
   <label><span id="duration-point-label">Izberite točko na krivulji (% pokritega časa)</span>
    <input aria-labelledby="duration-point-label" type="range" min="0" max={Math.max(0,pickPoints.length-1)} step="1" value={selected??0} aria-valuetext={spoken} disabled={!pickPoints.length} onkeydown={sliderKeydown} onfocus={()=>{if(selected===null)selected=0;}} oninput={e=>selected=Number(e.currentTarget.value)}/>
   </label>
   <p class="instructions">Premaknite drsnik ali povlecite po grafu. Tipkovnica: puščici levo/desno za točko, Page Up/Down za večji korak, Home/End za začetek/konec.</p>
  </div>
  <div class="interval-readout" aria-label="Vrednosti izbrane točke krivulje">
   <p class="interval-time">{active?`Pri ${metricLabel(active.percent,2)} % pokritega časa (≥ ${metricLabel(active.hours)} h)`: 'Izberite točko za natančne vrednosti'}</p>
   <dl>
    {#each series as s}
     {@const p=activeByDirection.get(s.direction)}
     <div><dt><i class:export={s.direction==='export'}></i>{directionLabel(s.direction)}</dt><dd>{p?`${metricLabel(p.powerKw,6)} kW`:'—'}{#if p}<small>trajanje vsaj te moči: {metricLabel(p.hours)} h · {metricLabel(p.percent,2)} %</small>{/if}</dd></div>
    {/each}
    {#if showThreshold}<div><dt><i class="threshold"></i>Analitični prag</dt><dd>{decimalLabel(series[0].threshold.powerKw)} kW<small>referenčna črta; čas nad pragom je izračunan ločeno (strogo &gt;)</small></dd></div>{/if}
   </dl>
  </div>
 {:else}
  <p class="note">Ni uporabnih meritev za krivuljo trajanja. Ko bodo na voljo uporabni intervali, se bo krivulja prikazala tukaj.</p>
 {/if}
 <p class="hint">Krivulja prikazuje moč, razvrščeno od največje do najmanjše. Vodoravna os je delež pokritega časa, ne koledarski čas. Prekinitve v podatkih zmanjšajo pokriti čas; manjkajoči intervali niso prikazani kot ničelna moč.</p>
</div>
<style>
 .duration-chart{min-width:0}.legend{display:flex;gap:16px 24px;align-items:center;margin:12px 0 16px;font-size:16px;flex-wrap:wrap}.legend span{display:flex;align-items:center;gap:8px}.legend i{display:inline-block;width:18px;height:3px;background:var(--data-import);flex-shrink:0}.legend .export{background:repeating-linear-gradient(to right,var(--data-export) 0 5px,transparent 5px 8px)}.legend .threshold{background:repeating-linear-gradient(to right,var(--muted-foreground) 0 3px,transparent 3px 7px)}.legend small{color:var(--muted-foreground);font-size:14px}.chart{width:100%;min-width:0;touch-action:pan-y}.chart :global(.lc-axis text){fill:var(--muted-foreground);font-family:'Geist Variable',sans-serif;font-variant-numeric:tabular-nums;stroke:none;stroke-width:0}.interval-selection{max-width:760px;margin:8px 0 20px}.interval-selection label{display:grid;gap:6px;font-size:16px;line-height:1.75}input{width:100%;min-height:44px;accent-color:var(--text-accent);cursor:pointer}input:focus-visible{outline:2px solid var(--text-accent);outline-offset:3px}.instructions,.hint{font-size:16px;line-height:1.75;color:var(--muted-foreground);margin:8px 0 0}.interval-readout{max-width:850px;margin:16px 0 20px;padding:18px 0;border-block:1px solid var(--border)}.interval-time{font-size:18px;font-weight:550;line-height:1.7;margin-bottom:14px;font-variant-numeric:tabular-nums}dl{display:grid;gap:12px}dl>div{display:flex;align-items:start;justify-content:space-between;gap:20px;line-height:1.7;font-size:16px}dt{display:flex;align-items:center;gap:10px;color:var(--muted-foreground)}dd{text-align:right;font-size:18px;overflow-wrap:anywhere;min-width:0;font-variant-numeric:tabular-nums}dd small{display:block;color:var(--muted-foreground);font-size:14px;margin-top:4px}.note{font-size:16px;line-height:1.8;background:var(--secondary);border-left:3px solid var(--text-accent);padding:16px 20px;margin:20px 0}@media(max-width:600px){.legend{display:grid;gap:10px}.interval-readout dl>div{display:grid;gap:6px}dd{text-align:left}}
</style>
