<script lang="ts">
 import { ChartCore, Svg, Axis, Grid, Spline, Points } from 'layerchart/svg';
 import { scaleBand } from 'd3-scale';
 import type { PeriodAnalytics } from '#lib/types/energy.js';
 import { decimalLabel, utcOffset } from '#lib/charts/daily.js';
 let { result, mode }: { result:PeriodAnalytics; mode:'energy'|'power'|'net' }=$props();
 let fromPowerRegister=$derived(
  !result.summary.series.some(s=>s.quantity==='energy'&&s.direction==='import'&&s.analysis.coverage.usableIntervals>0)
  && result.summary.series.some(s=>s.quantity==='power'&&s.direction==='import'&&s.analysis.coverage.usableIntervals>0)
 );
 let data=$derived(result.buckets.map((bucket,i)=>{
  const imported=bucket.series.find(s=>s.quantity==='energy'&&s.direction==='import')?.analysis;
  const exported=bucket.series.find(s=>s.quantity==='energy'&&s.direction==='export')?.analysis;
  const a=imported?.available;
  const b=exported?.available;
  const power=fromPowerRegister?bucket.series.find(s=>s.quantity==='power'&&s.direction==='import')?.analysis:imported;
  const first=mode==='energy'?a?.energyKwh:mode==='power'?power?.available.averagePowerKw:bucket.energyBalance.available.netImportKwh;
  const second=mode==='energy'?b?.energyKwh:mode==='power'?power?.available.maximumPowerKw:null;
  return {x:String(i),bucket,first:first==null?null:Number(first),second:second==null?null:Number(second),firstExact:first??null,secondExact:second??null,
   complete:mode==='energy'?[imported?.coverage.status==='complete',exported?.coverage.status==='complete']:
    mode==='power'?[power?.coverage.status==='complete']:[bucket.energyBalance.complete]};
 }));
 let values=$derived(data.flatMap(d=>[d.first,d.second]).filter((n):n is number=>n!==null));
 let minimum=$derived(Math.min(0,...values)),maximum=$derived(Math.max(0,...values));
 let domain=$derived([minimum<0?minimum*1.08:0,maximum>0?maximum*1.08:minimum<0?0:1]);
 let firstColor=$derived(mode==='power'?'var(--data-average)':'var(--data-import)');
 let secondColor=$derived(mode==='power'?'var(--data-peak)':'var(--data-export)');
 let unit=$derived(mode==='power'?'kW':'kWh');
 let labels=$derived(mode==='energy'?['Prevzem','Oddaja']:mode==='power'?['Povprečna moč','Najvišja 15-minutna povprečna moč']:['Neto odjem']);
 let ticks=$derived(data.filter((_,i)=>i%Math.max(1,Math.ceil(data.length/6))===0||i===data.length-1).map(d=>d.x));
 const dateLabel=(utc:string,resolution:string)=>new Intl.DateTimeFormat('sl-SI',{timeZone:'Europe/Ljubljana',...(resolution==='month'?{month:'short',year:'2-digit'}:resolution==='hour'?{day:'numeric',month:'numeric',hour:'2-digit',minute:'2-digit'}:{day:'numeric',month:'numeric'})}).format(new Date(utc));
 const padding={top:16,right:24,bottom:68,left:65};
 let selected=$state(0);
 let active=$derived(data[selected]);
 $effect(()=>{void result;selected=0;});
 const selectedLabel=(bucket:PeriodAnalytics['buckets'][number])=>result.resolution==='hour'
  ? `${dateLabel(bucket.startUtc,result.resolution)} · ${utcOffset(Date.parse(bucket.startUtc))}`
  : bucket.label;
 const valueLabel=(value:string|null)=>value===null?'Ni uporabne meritve':`${decimalLabel(value)} ${unit}`;
 let spoken=$derived(active
  ? `${selectedLabel(active.bucket)}. ${labels[0]}: ${valueLabel(active.firstExact)}.${labels[1]?` ${labels[1]}: ${valueLabel(active.secondExact)}.`:''}`
  : 'Ni časovnih skupin.');
 function selectAt(event:PointerEvent){
  if(!(event.currentTarget instanceof HTMLElement)||!data.length)return;
  const bounds=event.currentTarget.getBoundingClientRect();
  const width=bounds.width-padding.left-padding.right;
  if(width<=0)return;
  const x=(event.clientX-bounds.left-padding.left)/width;
  if(x>=0&&x<=1)selected=Math.min(data.length-1,Math.floor(x*data.length));
 }
</script>
<div class="legend"><span><i style:background={firstColor}></i>{mode==='net'?'Presežek odjema (+)':labels[0]}</span>{#if mode!=='net'}<span><i style:background={secondColor}></i>{labels[1]}</span>{:else}<span><i style:background="var(--data-export)"></i>Presežek oddaje (−)</span>{/if}<small>{unit}</small></div>
<div class="chart" role="img" aria-label={`${labels.join(' in ')} po časovnih skupinah v ${unit}. Vrednosti posamezne skupine lahko pregledate z drsnikom pod grafom.`} onpointermove={event=>{if(event.pointerType==='mouse')selectAt(event);}} onpointerdown={selectAt}>
 <ChartCore {data} x="x" y="first" xScale={scaleBand().padding(0.25)} xDomain={data.map(d=>d.x)} yDomain={domain} yNice={false} height={320} motion="none" {padding} tooltipContext={false}>
  {#snippet children({context})}
   <Svg>
    <Grid y={{stroke:'var(--border)',strokeWidth:0.6}} />
    {#if active}
     {@const width=context.xScale.bandwidth?.()??0}
     {@const x=(context.xScale(active.x)??0)+width/2}
     <line x1={x} x2={x} y1={context.yScale(domain[0])} y2={context.yScale(domain[1])} stroke="var(--foreground)" stroke-opacity="0.6" stroke-dasharray="4 4" />
    {/if}
    {#if mode==='power'}
     <Spline y="first" defined={(d:{first:number|null})=>d.first!==null} stroke={firstColor} strokeWidth={2} motion="none" />
     <Spline y="second" defined={(d:{second:number|null})=>d.second!==null} stroke={secondColor} stroke-dasharray="5 4" strokeWidth={2} motion="none" />
     <Points data={data.filter(d=>d.first!==null)} y="first" r={2.5} fill={firstColor} />
     <Points data={data.filter(d=>d.second!==null)} y="second" r={2.5} fill={secondColor} />
    {:else}
     {#each data as d (d.x)}
      {@const x=context.xScale(d.x)??0}{@const width=(context.xScale.bandwidth?.()??0)}
      {#each (mode==='energy'?[d.first,d.second]:[d.first]) as value,j}
       {#if value!==null}
        <rect x={x+(mode==='energy'?j*width/2:0)} y={Math.min(context.yScale(0),context.yScale(value))} width={mode==='energy'?width/2:width} height={Math.max(value===0?1:0,Math.abs(context.yScale(value)-context.yScale(0)))} fill={mode==='net'&&value<0?'var(--data-export)':j===0?firstColor:secondColor} opacity={d.complete[j]?1:0.55}>
         <title>{selectedLabel(d.bucket)} · {labels[j]}: {valueLabel(j===0?d.firstExact:d.secondExact)}</title>
        </rect>
       {/if}
      {/each}
     {/each}
    {/if}
    <Axis placement="left" ticks={5} format={n=>new Intl.NumberFormat('sl-SI',{maximumFractionDigits:2}).format(n)} tickMarks={false} tickLabelProps={{stroke:'none',strokeWidth:0,fontSize:14}} />
    <Axis placement="bottom" tickMultiline {ticks} format={x=>dateLabel(data[Number(x)].bucket.startUtc,result.resolution)+(result.resolution==='hour'?'\n'+utcOffset(Date.parse(data[Number(x)].bucket.startUtc)):'')} tickOcclusion tickMarks={false} tickLabelProps={{stroke:'none',strokeWidth:0,fontSize:14}} />
   </Svg>
  {/snippet}
 </ChartCore>
</div>
{#if active}
 <section class="selection" aria-label="Izbrana časovna skupina">
  {#if data.length>1}
   <label>Izberite časovno skupino
    <input type="range" min="0" max={data.length-1} step="1" value={selected} aria-valuetext={spoken} oninput={event=>selected=event.currentTarget.valueAsNumber} />
   </label>
  {/if}
  <strong>{selectedLabel(active.bucket)}</strong>
  <dl>
   <div><dt>{labels[0]}</dt><dd>{valueLabel(active.firstExact)}</dd></div>
   {#if labels[1]}<div><dt>{labels[1]}</dt><dd>{valueLabel(active.secondExact)}</dd></div>{/if}
  </dl>
  {#if mode==='net'}
   <small>Skupni uporabni intervali: {active.bucket.energyBalance.matchedIntervals} / {active.bucket.energyBalance.expectedIntervals}</small>
  {:else}
   {#if !active.complete.every(Boolean)}<small>Del odčitkov v tej skupini manjka ali je izločen iz izračuna.</small>{/if}
  {/if}
  {#if mode==='power'}<small>{fromPowerRegister ? 'Vir: meritve povprečne moči (P+).' : 'Vir: povprečna moč, izračunana iz prevzete energije (A+).'}</small>{/if}
 </section>
{/if}
<style>
 .chart{min-width:0;width:100%;color:var(--muted-foreground);touch-action:pan-y}
 .chart :global(.lc-axis text){fill:var(--muted-foreground);font-family:'Geist Variable',sans-serif;font-weight:400;font-variant-numeric:tabular-nums;stroke:none;stroke-width:0}
 .legend{display:flex;flex-wrap:wrap;gap:12px 24px;align-items:center;font-size:16px;margin:18px 0 8px}
 .legend span{display:flex;align-items:center;gap:8px}.legend i{width:12px;height:4px;background:var(--chart-line)}.legend small{color:var(--muted-foreground);margin-left:auto}
 .selection{display:grid;gap:0.6rem;border-top:1px solid var(--border);padding-block:1rem}
 .selection label{display:grid;gap:0.25rem}
 .selection input{width:100%;min-height:44px;accent-color:var(--text-accent)}
 .selection input:focus-visible{outline:2px solid var(--text-accent);outline-offset:3px}
 .selection dl{display:flex;flex-wrap:wrap;gap:0.6rem 2rem}
 .selection dt,.selection small{color:var(--muted-foreground)}
 .selection dd{font-weight:600;font-variant-numeric:tabular-nums}
</style>
