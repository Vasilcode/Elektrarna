<script lang="ts">
	import { ArrowLeft, ArrowRight, FileText, Plug, Upload } from '@lucide/svelte';
	import StandaloneHeader from '#lib/components/navigation/standalone-header.svelte';
</script>

<svelte:head>
	<title>Dodaj podatke | elektrarna.si</title>
	<meta name="description" content="Povežite Moj Elektro, naložite meritve ali vnesite račun za elektriko." />
</svelte:head>

<div class="data-hub">
	<StandaloneHeader />

	<main>
		<a class="back" href="/"><ArrowLeft size={18} aria-hidden="true" /> Nazaj na pregled</a>
		<h1>Dodajte podatke o elektriki</h1>
		<p class="intro">Za dnevni pregled potrebujete 15-minutne meritve iz Moj Elektro ali datoteke CSV. Z računom za elektriko lahko spremljate stroške po obračunskih obdobjih.</p>

		<ul class="methods" aria-label="Načini dodajanja podatkov">
			<li class="connection">
				<Plug class="method-icon" size={24} aria-hidden="true" />
				<div>
					<h2>Imam dostop do Moj Elektro</h2>
					<p>V portalu Moj Elektro poiščite številko svojega merilnega mesta (EIMM). V razdelku <strong>API storitve</strong> ustvarite žeton in ga takoj kopirajte. Po preverjanju dostopa uvozimo meritve za zadnjih sedem zaključenih dni.</p>
					<a class="action primary" href="/podatki/moj-elektro">Poveži Moj Elektro <ArrowRight size={17} aria-hidden="true" /></a>
				</div>
			</li>
			<li>
				<Upload class="method-icon" size={24} aria-hidden="true" />
				<div>
					<h2>Imam datoteko z meritvami</h2>
					<p>V portalu Moj Elektro izvozite 15-minutne meritve v datoteko CSV. Izvoz lahko pripravi tudi oseba z dostopom do vašega merilnega mesta. Pred uvozom boste videli merilno mesto in obdobje.</p>
					<a class="action" href="/podatki/datoteka">Naloži datoteko <ArrowRight size={17} aria-hidden="true" /></a>
				</div>
			</li>
			<li>
				<FileText class="method-icon" size={24} aria-hidden="true" />
				<div>
					<h2>Pri roki imam račun za elektriko</h2>
					<p>Z računa prepišite obračunsko obdobje in skupni znesek za plačilo. Če želite, dodajte še obračunano energijo v kWh.</p>
					<a class="action" href="/podatki/racuni">Vnesi račun <ArrowRight size={17} aria-hidden="true" /></a>
				</div>
			</li>
		</ul>
	</main>
</div>

<style>
	.data-hub { max-width: 1080px; margin-inline: auto; padding-inline: var(--standalone-gutter); }
	main { max-width: 760px; margin: var(--standalone-main-spacing) auto 64px; }
	.back, .action {
		display: inline-flex;
		align-items: center;
		gap: 0.55rem;
		min-height: 2.75rem;
		font-weight: 600;
	}
	.back { color: var(--text-accent); text-decoration: underline; text-underline-offset: 0.2em; }
	h1 { margin: 8px 0 12px; font-size: clamp(1.9rem, 5vw, 2.65rem); line-height: 1.15; font-weight: 650; }
	h2 { font-size: 1.18rem; font-weight: 650; line-height: 1.35; }
	p { margin: 0.45rem 0 0; color: var(--muted-foreground); line-height: 1.6; }
	.intro { font-size: 1.08rem; }
	.methods { display: grid; gap: 1rem; margin: 1.5rem 0 0; padding: 0; list-style: none; }
	.methods li {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: 0.85rem;
		align-items: start;
		padding: 1rem clamp(0.7rem, 3vw, 1.2rem);
		border-bottom: 1px solid var(--border);
	}
	.methods .connection { background: var(--summary-background); border-radius: 0.35rem; border-bottom: 0; }
	.methods li :global(.method-icon) { margin-top: 0.15rem; color: var(--text-accent); }
	.action { margin-top: 0.65rem; padding: 0.45rem 0.65rem; border: 1px solid var(--field-border); border-radius: 0.3rem; }
	.action:hover { background: var(--secondary); }
	.action.primary { background: var(--button-bg); border-color: var(--button-bg); color: var(--button-text); }
	.action.primary:hover { background: var(--button-hover); border-color: var(--button-hover); }
	a:focus-visible { outline: 2px solid var(--ring); outline-offset: 3px; }
</style>
