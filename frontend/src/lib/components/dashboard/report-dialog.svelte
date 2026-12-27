<script lang="ts">
 import { ArrowRight, FileText } from '@lucide/svelte';
 import { tick } from 'svelte';
 import DetailDialog from '#lib/components/ui/detail-dialog.svelte';
 import { Button } from '#lib/components/ui/button/index.js';
 import type { FinanceReportInput, MeterAvailability } from '#lib/types/energy.js';

 let {
  id, availability, from, to, pro, financeInput = null, featured = false
 }: {
  id: string;
  availability: MeterAvailability;
  from: string;
  to: string;
  pro: boolean;
  financeInput?: FinanceReportInput | null;
  featured?: boolean;
 } = $props();

 let open = $state(false);
 let reportFinance = $state.raw<{meterId:number;input:FinanceReportInput} | null>(null);
 let financeRange = $state<{from:string;to:string} | null>(null);
 let financeHeading = $state<HTMLHeadingElement>();
 let reportHeading = $state<HTMLHeadingElement>();
 const reportsModule = () => import('./energy-reports.svelte');
 const financeModule = () => import('./finance-workspace.svelte');
 let availableFinance = $derived(reportFinance?.meterId === availability.meter.id ? reportFinance.input : financeInput);

 async function openFinance(from:string,to:string) {
  financeRange = {from,to};
  await tick();
  financeHeading?.focus();
 }

 async function backToReport() {
  financeRange = null;
  await tick();
  reportHeading?.focus();
 }

 $effect(() => {
  if (!open) financeRange = null;
 });
</script>

<DetailDialog {id} class={featured ? 'report-entry featured' : 'report-entry'} bind:open title="Poročila in izvoz" priority={featured ? 'important' : 'standard'} icon={FileText} wide>
 {#snippet label()}
  {#if featured}
   <span class="entry-copy">
    <strong>Poročila in izvoz</strong>
    <span>Povzetek izbranega obdobja v PDF, Excelu ali CSV.</span>
   </span>
   <span class="entry-action">Pripravi poročilo <ArrowRight size={18} aria-hidden="true" /></span>
  {:else}
   Poročila in izvoz
  {/if}
 {/snippet}
 {#if open}
  {#await reportsModule()}
   <p role="status">Nalagam nastavitve poročila …</p>
  {:then {default: Reports}}
   <div hidden={financeRange !== null}>
    <h3 class="sr-only" tabindex="-1" bind:this={reportHeading}>Nastavitve poročila</h3>
    <Reports {availability} {from} {to} {pro} financeInput={availableFinance} onOpenFinance={pro ? openFinance : undefined} />
   </div>
   {#if financeRange}
    {@const meterId = availability.meter.id}
    <section class="report-finance" aria-label="Finančni izračun za poročilo">
     <Button variant="outline" onclick={backToReport}>Nazaj na poročilo</Button>
     <h3 tabindex="-1" bind:this={financeHeading}>Finančni izračun za izbrano obdobje</h3>
     {#await financeModule()}
      <p role="status">Pripravljam finančni pregled …</p>
     {:then {default: FinanceWorkspace}}
      <FinanceWorkspace {meterId} from={financeRange.from} to={financeRange.to}
       onConfirmed={input => reportFinance = {meterId,input}} />
     {:catch}
      <p role="alert">Finančnega pregleda ni mogoče odpreti.</p>
     {/await}
    </section>
   {/if}
  {:catch}
   <p role="alert">Poročil ni mogoče odpreti. Osvežite stran.</p>
  {/await}
 {/if}
</DetailDialog>

<style>
 .report-finance { display: grid; gap: 16px; }
 .report-finance > :global(button) { justify-self: start; }
 .report-finance h3 { font-size: clamp(18px, 3vw, 22px); line-height: 1.4; font-weight: 550; }
 :global(.report-entry) { margin: 28px 0; min-width: 0; }
 :global(.report-entry.featured > .detail-trigger) {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  gap: 12px 16px;
  width: 100%;
  padding: 18px 22px;
  border-radius: 6px;
 }
 .entry-copy { display: grid; gap: 3px; white-space: normal; }
 .entry-copy strong { font-size: 18px; font-weight: 600; }
 .entry-copy span { color: var(--muted-foreground); font-size: 15px; font-weight: 400; }
 .entry-action {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  color: var(--text-accent);
  font-size: 16px;
  font-weight: 600;
 }
 @media (max-width: 600px) {
  :global(.report-entry.featured > .detail-trigger) {
   grid-template-columns: auto minmax(0, 1fr);
   padding: 14px 16px;
   gap: 8px 12px;
  }
  .entry-action { grid-column: 2; justify-self: start; white-space: normal; }
 }
</style>
