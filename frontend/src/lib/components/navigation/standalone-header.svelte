<script lang="ts">
	import BrandLogo from '#lib/components/brand/brand-logo.svelte';
	import ThemeToggle from '#lib/components/theme/theme-toggle.svelte';
</script>

<header>
	<a href="/" aria-label="elektrarna.si – nazaj na pregled"><BrandLogo /></a>
	<ThemeToggle />
</header>

<style>
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		padding-block: clamp(12px, 2.5vw, 24px);
		border-bottom: 1px solid var(--border);
	}

	a {
		display: inline-flex;
		align-items: center;
		min-height: 44px;
	}
</style>
