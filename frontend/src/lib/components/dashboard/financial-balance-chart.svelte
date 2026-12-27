<script lang="ts">
	import { Axis, ChartCore, Grid, Svg } from 'layerchart/svg';
	import { scaleBand } from 'd3-scale';
	import type { FinancialRow } from '#lib/types/energy.js';
	import { decimalLabel } from '#lib/charts/daily.js';
	import { calendarLabel } from '#lib/charts/overview.js';

	let { rows }: { rows: FinancialRow[] } = $props();
	let selectedPeriod = $state('');
	let scroller = $state<HTMLDivElement>();
	let data = $derived(rows.map((row, index) => {
		const balance = row.valuation?.balanceEur ?? null;
		return {
			key: String(index),
			period: `${row.from}/${row.to}`,
			row,
			balance,
			value: balance === null ? null : Number(balance)
		};
	}));
	let active = $derived(data.find(item => item.period === selectedPeriod)
		?? data.find(item => item.balance !== null) ?? data[0]);
	let values = $derived(data.flatMap(item => item.value === null ? [] : [item.value]));
	let low = $derived(Math.min(0, ...values));
	let high = $derived(Math.max(0, ...values));
	const padding = { top: 16, right: 24, bottom: 66, left: 64 };
	const bandPadding = 0.35;
	const axisNumber = new Intl.NumberFormat('sl-SI', { maximumFractionDigits: 2 });

	function amount(balance: string, value: number) {
		return `${value > 0 ? '+' : ''}${decimalLabel(balance)} €`;
	}

	function describe(value: number | null) {
		if (value === null) return 'Znesek ni na voljo';
		if (value > 0) return 'Vrednost oddaje je višja od stroška prevzema';
		if (value < 0) return 'Strošek prevzema je višji od vrednosti oddaje';
		return 'Vrednost oddaje in strošek prevzema sta enaka';
	}

	function select(period: string, reveal = false) {
		selectedPeriod = period;
		if (!reveal) return;
		const index = data.findIndex(item => item.period === period);
		const marker = scroller?.querySelector(`[data-finance-period="${index}"]`);
		if (!marker || !scroller) return;
		const content = marker.getBoundingClientRect();
		const viewport = scroller.getBoundingClientRect();
		if (content.left < viewport.left || content.right > viewport.right) {
			scroller.scrollLeft += (content.left + content.right - viewport.left - viewport.right) / 2;
		}
	}

	function selectByPointer(event: PointerEvent) {
		const marker = event.target instanceof Element ? event.target.closest('[data-finance-period]') : null;
		const index = marker?.getAttribute('data-finance-period');
		if (index != null && data[Number(index)]) select(data[Number(index)].period);
	}
</script>

{#if active}
	<div class="balance-visual">
		{#if values.length}
			<p class="chart-key">Nad črto 0 € je višja vrednost oddaje. Pod njo je višji strošek prevzema.</p>
			<div class="scroll" bind:this={scroller}>
				<div
					class="chart"
					style:min-width={rows.length > 4 ? `${Math.max(560, rows.length * 82)}px` : undefined}
					role="img"
					aria-label="Saldo energije po obdobjih v evrih. Natančni zneski so dostopni z izbiro obdobja pod grafom."
					onpointerup={selectByPointer}
				>
					<ChartCore
						{data} x="key" y="value" xScale={scaleBand().padding(bandPadding)} xDomain={data.map(item => item.key)}
						yDomain={[low < 0 ? low * 1.1 : 0, high > 0 ? high * 1.1 : low < 0 ? 0 : 1]}
						yNice={false} height={280} {padding} motion="none" tooltipContext={false}
					>
						{#snippet children({ context })}
							<Svg>
								<Grid y={{ stroke: 'var(--border)', strokeWidth: 0.6 }} />
								{#each data as item (item.key)}
									{@const x = context.xScale(item.key) ?? 0}
									{@const width = context.xScale.bandwidth?.() ?? 0}
									{@const gap = width * bandPadding / (2 * (1 - bandPadding))}
									{#if active.period === item.period}
										<rect x={x - gap} y="0" width={width + gap * 2} height={context.height} fill="var(--foreground)" opacity="0.07" />
									{/if}
									{#if item.value !== null}
										<rect
											{x} {width} y={Math.min(context.yScale(0), context.yScale(item.value))}
											height={Math.max(item.value === 0 ? 2 : 0, Math.abs(context.yScale(item.value) - context.yScale(0)))}
											fill={item.value > 0 ? 'var(--data-positive)' : item.value < 0 ? 'var(--data-negative)' : 'var(--muted-foreground)'}
											opacity={item.row.calendarPartial ? 0.65 : 1}
										/>
									{/if}
									<rect data-finance-period={item.key} x={x - gap} y="0" width={width + gap * 2} height={context.height} fill="transparent" />
								{/each}
								<line x1="0" x2={context.width} y1={context.yScale(0)} y2={context.yScale(0)} stroke="var(--foreground)" opacity="0.65" pointer-events="none" />
								<Axis placement="left" ticks={5} format={n => `${axisNumber.format(n)} €`} tickMarks={false} tickLabelProps={{ stroke: 'none', strokeWidth: 0, fontSize: 14 }} />
								<Axis placement="bottom" format={x => (data[Number(x)]?.row.label ?? '').replace(' ', '\n').replace('/', '/\n')} tickMultiline tickOcclusion={rows.length > 4} tickMarks={false} tickLabelProps={{ stroke: 'none', strokeWidth: 0, fontSize: 14 }} />
							</Svg>
						{/snippet}
					</ChartCore>
				</div>
			</div>
		{:else}
			<p class="chart-key">Za izbrana obdobja ni denarnih rezultatov.</p>
		{/if}

		<div class="period-details">
			{#if data.length > 1}
				<label>
					Obdobje prikaza
					<select value={active.period} onchange={event => select(event.currentTarget.value, true)}>
						{#each data as item (item.key)}
							<option value={item.period}>{item.row.label}</option>
						{/each}
					</select>
				</label>
			{:else}
				<strong>{active.row.label}</strong>
			{/if}
			<div class="readout" aria-live="polite">
				<p class="dates">
					{calendarLabel(active.row.from)}{#if active.row.from !== active.row.to} – {calendarLabel(active.row.to)}{/if}
					{#if active.row.calendarPartial}<span>Del obdobja</span>{/if}
				</p>
				{#if active.value !== null && active.balance !== null}
					<p class="balance">{amount(active.balance, active.value)}</p>
				{/if}
				<p>{describe(active.value)}.</p>
				<p class="dates">Uporabni intervali v obeh smereh: {active.row.coverage.matchedIntervals} od {active.row.coverage.expectedIntervals}.</p>
			</div>
		</div>
	</div>
{:else}
	<p class="chart-key">Za prikaz ni na voljo nobenega obdobja.</p>
{/if}

<style>
	.balance-visual, .chart { min-width: 0; width: 100%; }
	.scroll { max-width: 100%; overflow-x: auto; }
	.chart :global(.lc-axis text) { fill: var(--muted-foreground); font-family: 'Geist Variable', sans-serif; stroke: none; stroke-width: 0; font-variant-numeric: tabular-nums; }
	.chart-key, .dates { color: var(--muted-foreground); font-size: 15px; line-height: 1.6; }
	.period-details { border-top: 1px solid var(--border); display: grid; gap: 12px; margin-block: 4px 16px; padding-block: 16px; }
	label { display: grid; gap: 6px; justify-self: start; max-width: 100%; }
	select { min-height: 44px; min-width: 0; max-width: 100%; padding: 8px; border: 1px solid var(--border); border-radius: var(--radius); background: var(--background); color: var(--foreground); }
	select:focus-visible { outline: 2px solid var(--text-accent); outline-offset: 3px; }
	.readout { display: grid; gap: 4px; }
	.dates span { display: inline-block; margin-inline-start: 8px; }
	.balance { font-size: 24px; font-weight: 650; font-variant-numeric: tabular-nums; }
</style>
