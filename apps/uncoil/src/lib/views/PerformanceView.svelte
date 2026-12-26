<script lang="ts">
	// DPI, polling rate and the scroll wheel. On `nostore` mice the current DPI is live (sent as you drag,
	// never stored, like pressing the mouse's DPI button); on `varstore` mice it goes through the two-step
	// onboard write. DPI stages, the polling rate and the scroll wheel settings are stored in the mouse, so
	// they go through the two-step onboard write and report what the mouse read back.
	import { onDestroy, onMount, untrack } from 'svelte';
	import { fade } from 'svelte/transition';
	import { ArrowDown, ArrowUp, Plus, X } from '@lucide/svelte';
	import Workspace from '#lib/components/Workspace.svelte';
	import { pageTitle } from '#lib/pages.ts';
	import Slider from '#lib/components/Slider.svelte';
	import Segmented from '#lib/components/Segmented.svelte';
	import Toggle from '#lib/components/Toggle.svelte';
	import WriteButton from '#lib/components/WriteButton.svelte';
	import CheckNotice from '#lib/components/CheckNotice.svelte';
	import PipeUnavailable from '#lib/components/PipeUnavailable.svelte';
	import { daemon } from '#lib/api.ts';
	import { pipe, loadDevices, errorText, experimentalBadge } from '#lib/daemon.svelte.ts';
	import { locked } from '#lib/checks.ts';
	import { ms } from '#lib/motion.ts';
	import type { Capabilities, Dpi, Feature, FeatureCheck, PerformanceState, ScrollState, WriteResult } from '#lib/types.ts';

	let { deviceId }: { deviceId: string } = $props();

	onMount(() => {
		if (!pipe.loaded) loadDevices();
	});
	const device = $derived(pipe.devices.find((d) => d.id === deviceId) ?? null);
	const present = $derived(!!device);
	const hasPerf = $derived(!!device && (device.features.includes('dpi') || device.features.includes('poll_rate')));
	const hasScrollFeature = $derived(!!device && device.features.includes('scroll'));

	let caps = $state<Capabilities | null>(null);
	let perf = $state<PerformanceState | null>(null);
	let scroll = $state<ScrollState | null>(null);
	let sawPrecision = $state(false);
	let loadError = $state<string | null>(null);
	let openConfirm = $state<'dpi' | 'poll' | 'stages' | 'scroll' | null>(null);
	let loadToken = 0;

	// Drafts, reset from what the mouse reports.
	let dpiX = $state(800);
	let dpiY = $state(800);
	let dpiLinked = $state(true);
	let stages = $state<Dpi[]>([]);
	let active = $state(1);
	let linked = $state(true);
	let poll = $state<number>(1000);

	type Outcome = { ok: boolean; text: string } | null;
	let liveTimer: ReturnType<typeof setTimeout> | undefined;
	let liveError = $state<string | null>(null);
	let dpiBusy = $state(false);
	let dpiOutcome = $state<Outcome>(null);
	let stagesBusy = $state(false);
	let stagesOutcome = $state<Outcome>(null);
	let pollBusy = $state(false);
	let pollOutcome = $state<Outcome>(null);
	let scrollBusy = $state(false);
	let scrollOutcome = $state<Outcome>(null);

	const fmt = (d: Dpi) => (d.x === d.y ? `${d.x}` : `${d.x}×${d.y}`);

	let lastSentDpi = '';
	let hasLoaded = $state(false);

	function adopt(p: PerformanceState, parts: { live?: boolean; stages?: boolean; poll?: boolean } = { live: true, stages: true, poll: true }) {
		perf = p;
		if (parts.live && p.dpi) {
			dpiX = p.dpi.x;
			dpiY = p.dpi.y;
			dpiLinked = p.dpi.x === p.dpi.y;
			lastSentDpi = `${p.dpi.x}x${p.dpi.y}`;
		}
		if (parts.stages && p.stages) {
			stages = p.stages.list.map((s) => ({ ...s }));
			active = p.stages.active;
			linked = p.stages.list.every((s) => s.x === s.y);
		}
		if (parts.poll && p.poll_hz !== null) poll = p.poll_hz;
	}

	async function loadDevice(id: string, wantPerf: boolean, wantScroll: boolean) {
		const token = ++loadToken;
		clearTimeout(liveTimer);
		hasLoaded = false;
		caps = null;
		perf = null;
		scroll = null;
		sawPrecision = false;
		lastSentDpi = '';
		loadError = null;
		liveError = null;
		dpiOutcome = null;
		stagesOutcome = null;
		pollOutcome = null;
		scrollOutcome = null;
		openConfirm = null;

		try {
			const [c, p, sc] = await Promise.all([
				daemon<Capabilities>('capabilities', id),
				wantPerf ? daemon<PerformanceState>('performance.get', id) : Promise.resolve(null),
				wantScroll ? daemon<ScrollState>('scroll.get', id) : Promise.resolve(null)
			]);
			if (token !== loadToken) return;
			caps = c;
			if (p) adopt(p);
			if (sc) adoptScroll(sc);
			hasLoaded = true;
		} catch (e) {
			if (token !== loadToken) return;
			loadError = errorText(e);
		}
	}

	// Track presence + feature booleans instead of the whole `device` object so 2s status polls never wipe drafts.
	$effect(() => {
		const id = deviceId;
		const p = hasPerf;
		const sc = hasScrollFeature;
		if (present) untrack(() => loadDevice(id, p, sc));
	});

	const features = $derived((['dpi', 'poll_rate', 'scroll'] as Feature[]).filter((f) => device?.features.includes(f)));
	const dpiLocked = $derived(locked(caps, 'dpi'));
	const pollLocked = $derived(locked(caps, 'poll_rate'));
	const scrollLocked = $derived(locked(caps, 'scroll'));
	const onchecks = (checks: FeatureCheck[]) => caps && (caps = { ...caps, checks });

	const min = $derived(perf?.dpi_min ?? 100);
	const max = $derived(perf?.dpi_max ?? 30000);
	const dpiStep = $derived(caps?.dpi_step ?? 50);
	const isStoredDpi = $derived(caps?.dpi_storage === 'varstore');
	const isLiveDpi = $derived(caps?.dpi_storage === 'nostore');
	const clamp = (v: number) => Math.min(max, Math.max(min, Math.round(v)));
	const LOG_STEPS = 1000;
	const DPI_PRESETS = [400, 800, 1600, 3200];
	const useLogDpi = $derived(min > 0 && max > min && max / min >= 4);
	const dpiPresets = $derived(DPI_PRESETS.filter((v) => v >= min && v <= max));
	const snapDpi = (v: number) => {
		const step = Math.max(1, dpiStep);
		return clamp(Math.round(v / step) * step);
	};
	const dpiToSlider = (dpi: number) => {
		if (!useLogDpi) return clamp(dpi);
		const norm = Math.log(clamp(dpi) / min) / Math.log(max / min);
		return Math.round(Math.min(1, Math.max(0, norm)) * LOG_STEPS);
	};
	const sliderToDpi = (pos: number) => {
		if (!useLogDpi) return clamp(pos);
		if (pos <= 0) return min;
		if (pos >= LOG_STEPS) return max;
		return snapDpi(min * Math.pow(max / min, pos / LOG_STEPS));
	};
	const formatSliderDpi = (currentDpi: number) => (v: number) =>
		String(useLogDpi ? (v === dpiToSlider(currentDpi) ? currentDpi : sliderToDpi(v)) : v);

	function onDpiSliderKeydown(axis: 'both' | 'x' | 'y', e: KeyboardEvent) {
		if (!useLogDpi || !(e.target instanceof HTMLInputElement) || e.target.type !== 'range') return;
		const step = Math.max(1, dpiStep);
		const current = axis === 'y' ? dpiY : dpiX;
		let next: number | null = null;
		switch (e.key) {
			case 'ArrowRight':
			case 'ArrowUp':
				next = clamp(current + step);
				break;
			case 'ArrowLeft':
			case 'ArrowDown':
				next = clamp(current - step);
				break;
			case 'PageUp':
				next = clamp(current + step * 4);
				break;
			case 'PageDown':
				next = clamp(current - step * 4);
				break;
			case 'Home':
				next = min;
				break;
			case 'End':
				next = max;
				break;
		}
		if (next === null) return;
		e.preventDefault();
		if (axis === 'both') setBothDpi(next);
		else if (axis === 'x') dpiX = next;
		else dpiY = next;
	}

	function setDpiLinked(on: boolean) {
		dpiLinked = on;
		if (on) dpiY = dpiX;
	}
	function setBothDpi(v: number) {
		const c = clamp(v);
		dpiX = c;
		dpiY = c;
	}
	const dpiDirty = $derived(!!perf?.dpi && (dpiX !== perf.dpi.x || dpiY !== perf.dpi.y));

	// ---- live DPI (`nostore`): sent ~120 ms after the last change, no confirm -----------------------------
	onDestroy(() => clearTimeout(liveTimer));
	$effect(() => {
		const x = dpiX;
		const y = dpiY;
		const id = deviceId;
		const live = isLiveDpi;
		const hasCaps = !!caps;
		const lockedNow = dpiLocked;
		clearTimeout(liveTimer);
		if (!hasCaps || !live || !untrack(() => perf?.dpi) || lockedNow) return;
		const reqKey = `${x}x${y}`;
		if (reqKey === lastSentDpi) return;
		liveTimer = setTimeout(async () => {
			lastSentDpi = reqKey;
			try {
				const p = await daemon<PerformanceState>('performance.set', id, { dpi: { x, y } });
				if (id !== deviceId) return;
				if (perf) perf.dpi = p.dpi;
				liveError = null;
			} catch (e) {
				if (id !== deviceId) return;
				lastSentDpi = '';
				liveError = errorText(e);
			}
		}, 120);
	});

	function typedDpi(axis: 'x' | 'y' | 'both', e: Event) {
		const el = e.currentTarget as HTMLInputElement;
		const trimmed = el.value.trim();
		const current = axis === 'y' ? dpiY : dpiX;
		if (trimmed === '' || el.validity.badInput) {
			el.value = String(current);
			return;
		}
		const v = Number(trimmed);
		if (!Number.isFinite(v)) {
			el.value = String(current);
			return;
		}
		const c = clamp(v);
		if (axis === 'both') {
			dpiX = c;
			dpiY = c;
		} else if (axis === 'x') {
			dpiX = c;
		} else {
			dpiY = c;
		}
		el.value = String(c);
	}

	async function saveDpi() {
		if (!perf?.dpi) return;
		const id = deviceId;
		const requested: Dpi = { x: dpiX, y: dpiY };
		dpiBusy = true;
		dpiOutcome = null;
		try {
			const r = await daemon<WriteResult<PerformanceState>>('performance.set', id, { dpi: requested, write: true });
			if (id !== deviceId) return;
			adopt(r.after, { live: true });
			const back = r.after.dpi ? `${fmt(r.after.dpi)} DPI` : 'no DPI reading';
			dpiOutcome = r.unchanged
				? { ok: true, text: 'It was already set that way.' }
				: r.verified
					? { ok: true, text: `Saved. The mouse reads back ${back}.` }
					: { ok: false, text: `Requested ${fmt(requested)} DPI, but the mouse reads back ${back}.` };
		} catch (e) {
			if (id !== deviceId) return;
			dpiOutcome = { ok: false, text: errorText(e) };
		} finally {
			dpiBusy = false;
		}
	}

	// ---- stages -------------------------------------------------------------------------------------------
	const stagesMax = $derived(perf?.stages_max ?? 0);
	const canTryStage = $derived(isLiveDpi && !!perf?.dpi);
	const valid = (v: number) => Number.isFinite(v) && v >= min && v <= max;
	const stagesValid = $derived(stages.length > 0 && stages.every((s) => valid(s.x) && valid(s.y)));
	const stagesDirty = $derived(!!perf?.stages && (active !== perf.stages.active || JSON.stringify(stages) !== JSON.stringify(perf.stages.list)));
	function setStage(i: number, axis: 'x' | 'y' | 'both', raw: string) {
		const trimmed = raw.trim();
		const v = trimmed === '' ? NaN : Math.round(Number(trimmed));
		stages = stages.map((s, j) => (j !== i ? s : axis === 'both' ? { x: v, y: v } : { ...s, [axis]: v }));
	}
	function addStage() {
		const last = stages[stages.length - 1]?.x ?? 800;
		const v = clamp(Number.isFinite(last) ? last * 2 : 800);
		stages = [...stages, { x: v, y: v }];
	}
	function removeStage(i: number) {
		stages = stages.filter((_, j) => j !== i);
		if (active > i + 1 || active > stages.length) active = Math.max(1, active - 1);
	}
	function moveStage(i: number, delta: -1 | 1) {
		const j = i + delta;
		if (j < 0 || j >= stages.length) return;
		const next = [...stages];
		const [item] = next.splice(i, 1);
		next.splice(j, 0, item);
		stages = next;
		if (active === i + 1) active = j + 1;
		else if (active === j + 1) active = i + 1;
	}
	function tryStage(s: Dpi) {
		if (!canTryStage || !valid(s.x) || !valid(s.y)) return;
		lastSentDpi = '';
		dpiX = s.x;
		dpiY = s.y;
		dpiLinked = s.x === s.y;
	}
	// Linking again copies each stage's X value to Y. An event, not an effect: an effect that reads and writes
	// `stages` loops on a cleared field, since NaN !== NaN.
	function setLinked(on: boolean) {
		linked = on;
		if (on) stages = stages.map((s) => ({ x: s.x, y: s.x }));
	}

	async function saveStages() {
		const id = deviceId;
		const requestedList = $state.snapshot(stages);
		const requestedActive = active;
		stagesBusy = true;
		stagesOutcome = null;
		try {
			const r = await daemon<WriteResult<PerformanceState>>('performance.set', id, { stages: { active: requestedActive, list: requestedList }, write: true });
			if (id !== deviceId) return;
			adopt(r.after, { live: true, stages: true });
			const st = r.after.stages;
			const back = st ? `${st.list.map(fmt).join(', ')} DPI, stage ${st.active} active` : 'no stages';
			stagesOutcome = r.unchanged
				? { ok: true, text: 'It was already set that way.' }
				: r.verified
					? { ok: true, text: `Saved. The mouse reads back ${back}.` }
					: { ok: false, text: `Requested ${requestedList.map(fmt).join(', ')} DPI (stage ${requestedActive} active), but the mouse reads back ${back}.` };
		} catch (e) {
			if (id !== deviceId) return;
			stagesOutcome = { ok: false, text: errorText(e) };
		} finally {
			stagesBusy = false;
		}
	}

	// ---- polling rate ---------------------------------------------------------------------------------
	const pollOptions = $derived((perf?.poll_rates ?? []).map((hz) => ({ value: String(hz), label: String(hz) })));
	const pollDirty = $derived(perf?.poll_hz !== null && perf?.poll_hz !== undefined && poll !== perf.poll_hz);
	async function savePoll() {
		const id = deviceId;
		const requested = poll;
		pollBusy = true;
		pollOutcome = null;
		try {
			const r = await daemon<WriteResult<PerformanceState>>('performance.set', id, { poll_hz: requested, write: true });
			if (id !== deviceId) return;
			adopt(r.after, { poll: true });
			pollOutcome = r.unchanged
				? { ok: true, text: 'It was already set that way.' }
				: r.verified
					? { ok: true, text: `Saved. The mouse reads back ${r.after.poll_hz ?? 'nothing'} Hz.` }
					: { ok: false, text: `Requested ${requested} Hz, but the mouse reads back ${r.after.poll_hz ?? 'nothing'} Hz.` };
		} catch (e) {
			if (id !== deviceId) return;
			pollOutcome = { ok: false, text: errorText(e) };
		} finally {
			pollBusy = false;
		}
	}

	// ---- scroll wheel ---------------------------------------------------------------------------------
	type ScrollMode = 'tactile' | 'free_spin' | 'precision_tactile';
	const SCROLL_LABELS: Record<ScrollMode, string> = {
		tactile: 'Tactile',
		free_spin: 'Free spin',
		precision_tactile: 'Precision tactile'
	};
	let mode = $state<ScrollMode>('tactile');
	let accel = $state(false);
	let reel = $state(false);
	function adoptScroll(sc: ScrollState) {
		scroll = sc;
		if (sc.mode === 'precision_tactile') sawPrecision = true;
		if (sc.mode !== null) mode = sc.mode;
		if (sc.acceleration !== null) accel = sc.acceleration;
		if (sc.smart_reel !== null) reel = sc.smart_reel;
	}
	const hasScroll = $derived(!!scroll && (scroll.mode !== null || scroll.acceleration !== null || scroll.smart_reel !== null));
	/** Only what changed and the mouse supports. */
	const scrollChanges = $derived.by(() => {
		const out: Partial<ScrollState> = {};
		if (!scroll) return out;
		if (scroll.mode !== null && mode !== scroll.mode) out.mode = mode;
		if (scroll.acceleration !== null && accel !== scroll.acceleration) out.acceleration = accel;
		if (scroll.smart_reel !== null && reel !== scroll.smart_reel) out.smart_reel = reel;
		return out;
	});
	const scrollDirty = $derived(Object.keys(scrollChanges).length > 0);
	const MODES = $derived.by(() => {
		const base: ScrollMode[] = caps?.scroll_modes?.length ? [...caps.scroll_modes] : ['tactile', 'free_spin'];
		if ((scroll?.mode === 'precision_tactile' || sawPrecision) && !base.includes('precision_tactile')) {
			base.push('precision_tactile');
		}
		return base.map((value) => ({ value, label: SCROLL_LABELS[value] }));
	});
	const onOff = (b: boolean) => (b ? 'on' : 'off');
	function scrollModeWords(m: ScrollMode) {
		if (m === 'tactile') return 'tactile';
		if (m === 'precision_tactile') return 'precision tactile';
		return 'free spin';
	}
	function scrollText(sc: Partial<ScrollState>) {
		const parts: string[] = [];
		if (sc.mode !== null && sc.mode !== undefined) parts.push(scrollModeWords(sc.mode));
		if (sc.acceleration !== null && sc.acceleration !== undefined) parts.push(`acceleration ${onOff(sc.acceleration)}`);
		if (sc.smart_reel !== null && sc.smart_reel !== undefined) parts.push(`Smart Reel ${onOff(sc.smart_reel)}`);
		return parts.join(', ') || 'nothing';
	}
	async function saveScroll() {
		const id = deviceId;
		const changes = $state.snapshot(scrollChanges);
		scrollBusy = true;
		scrollOutcome = null;
		try {
			const r = await daemon<WriteResult<ScrollState>>('scroll.set', id, { ...changes, write: true });
			if (id !== deviceId) return;
			adoptScroll(r.after);
			scrollOutcome = r.unchanged
				? { ok: true, text: 'It was already set that way.' }
				: r.verified
					? { ok: true, text: `Saved. The mouse reads back ${scrollText(r.after)}.` }
					: { ok: false, text: `Requested ${scrollText(changes)}, but the mouse reads back ${scrollText(r.after)}.` };
		} catch (e) {
			if (id !== deviceId) return;
			scrollOutcome = { ok: false, text: errorText(e) };
		} finally {
			scrollBusy = false;
		}
	}

	const dpiSummary = $derived(perf?.dpi ? `Current DPI · ${fmt(perf.dpi)} → ${fmt({ x: dpiX, y: dpiY })}` : undefined);
	const pollSummary = $derived(perf?.poll_hz != null ? `Polling rate · ${perf.poll_hz} Hz → ${poll} Hz` : undefined);
	const stagesSummary = $derived(
		perf?.stages
			? `DPI stages · ${perf.stages.list.map(fmt).join(', ')} (stage ${perf.stages.active}) → ${stagesValid ? `${stages.map(fmt).join(', ')} (stage ${active})` : 'invalid'}`
			: undefined
	);
	const scrollSummary = $derived(scroll && scrollDirty ? `Scroll wheel · ${scrollText(scrollChanges)}` : undefined);
	const hasLiveDpi = $derived(!!perf?.dpi && isLiveDpi);
	const hasStoredControls = $derived((!!perf?.dpi && isStoredDpi) || (!!perf?.stages && stagesMax > 0) || pollOptions.length > 0 || hasScroll);
	const isMixedScope = $derived(hasLiveDpi && hasStoredControls);
	const pageScope = $derived<'session' | 'device' | undefined>(!perf && !scroll ? undefined : isMixedScope ? undefined : hasLiveDpi ? 'session' : isStoredDpi || hasStoredControls ? 'device' : undefined);
</script>

{#if !pipe.loaded}
	<p class="loading">Connecting to the engine…</p>
{:else if pipe.unreachable || (!device && !hasLoaded)}
	<PipeUnavailable page="performance" unreachable={pipe.unreachable} />
{:else}
	<Workspace
		title={pageTitle('performance')}
		scope={pageScope}
		badge={experimentalBadge(deviceId)}
		subtitle={perf
			? isStoredDpi
				? `DPI, DPI stages${hasScroll ? ', the polling rate and the scroll wheel settings are' : ' and the polling rate are'} saved in the mouse, so they keep working without uncoil.`
				: `The current DPI changes right away and isn't stored. DPI stages${hasScroll ? ', the polling rate and the scroll wheel settings are' : ' and the polling rate are'} saved in the mouse, so they keep working without uncoil.`
			: 'The scroll wheel settings are saved in the mouse, so they keep working without uncoil.'}
	>
		{#if loadError}
			<p class="outcome bad" role="alert">{loadError}</p>
		{:else if perf || scroll}
			<CheckNotice {deviceId} {caps} {features} {onchecks} />
			<div class="grid">
				{#if perf?.dpi}
					<section class="card live" aria-labelledby="live-title">
						{#if isMixedScope}
							<div class="card-head">
								<h2 id="live-title" class="section-title">Current DPI</h2>
								<span class="scope-tag">{isStoredDpi ? 'Saved on the device · Works without uncoil' : 'Temporary · Ends when disconnected'}</span>
							</div>
						{:else}
							<h2 id="live-title" class="section-title">Current DPI</h2>
						{/if}
						<fieldset disabled={dpiLocked || dpiBusy}>
							<Toggle label="Same DPI for X and Y" bind:checked={() => dpiLinked, setDpiLinked} />
							{#if dpiLinked}
								<div class="dpi-row">
									<!-- svelte-ignore a11y_no_static_element_interactions -->
									<div class="slider" onkeydown={(e) => onDpiSliderKeydown('both', e)}>
										<Slider
											label="DPI"
											bind:value={() => dpiToSlider(dpiX), (v) => setBothDpi(sliderToDpi(v))}
											min={useLogDpi ? 0 : min}
											max={useLogDpi ? LOG_STEPS : max}
											step={useLogDpi ? 1 : dpiStep}
											format={formatSliderDpi(dpiX)}
											ends={['Slower pointer', 'Faster pointer']}
											disabled={dpiLocked || dpiBusy}
										/>
									</div>
									<input class="input num" type="number" aria-label="DPI" {min} {max} step={dpiStep} value={dpiX} onchange={(e) => typedDpi('both', e)} onblur={(e) => typedDpi('both', e)} />
								</div>
							{:else}
								<div class="dpi-row">
									<!-- svelte-ignore a11y_no_static_element_interactions -->
									<div class="slider" onkeydown={(e) => onDpiSliderKeydown('x', e)}>
										<Slider
											label="DPI X"
											bind:value={() => dpiToSlider(dpiX), (v) => (dpiX = sliderToDpi(v))}
											min={useLogDpi ? 0 : min}
											max={useLogDpi ? LOG_STEPS : max}
											step={useLogDpi ? 1 : dpiStep}
											format={formatSliderDpi(dpiX)}
											ends={['Slower', 'Faster']}
											disabled={dpiLocked || dpiBusy}
										/>
									</div>
									<input class="input num" type="number" aria-label="DPI X" {min} {max} step={dpiStep} value={dpiX} onchange={(e) => typedDpi('x', e)} onblur={(e) => typedDpi('x', e)} />
								</div>
								<div class="dpi-row">
									<!-- svelte-ignore a11y_no_static_element_interactions -->
									<div class="slider" onkeydown={(e) => onDpiSliderKeydown('y', e)}>
										<Slider
											label="DPI Y"
											bind:value={() => dpiToSlider(dpiY), (v) => (dpiY = sliderToDpi(v))}
											min={useLogDpi ? 0 : min}
											max={useLogDpi ? LOG_STEPS : max}
											step={useLogDpi ? 1 : dpiStep}
											format={formatSliderDpi(dpiY)}
											ends={['Slower', 'Faster']}
											disabled={dpiLocked || dpiBusy}
										/>
									</div>
									<input class="input num" type="number" aria-label="DPI Y" {min} {max} step={dpiStep} value={dpiY} onchange={(e) => typedDpi('y', e)} onblur={(e) => typedDpi('y', e)} />
								</div>
							{/if}
							{#if dpiPresets.length}
								<div class="presets" role="group" aria-label="Quick DPI presets">
									{#each dpiPresets as preset (preset)}
										<button
											type="button"
											class="preset-chip num"
											aria-pressed={dpiX === preset && dpiY === preset}
											onclick={() => setBothDpi(preset)}
										>{preset}</button>
									{/each}
								</div>
							{/if}
						</fieldset>
						{#if isStoredDpi}
							<p class="hint">Saved in this mouse's own memory, so changes apply after you confirm.</p>
							<WriteButton
								label="Save to mouse"
								summary={dpiSummary}
								warning="This DPI is saved in the mouse's own memory. Change it back and save again to undo."
								snapshotKey="{deviceId}|dpi|{perf.dpi.x}x{perf.dpi.y}|{dpiX}x{dpiY}"
								isOpen={openConfirm === 'dpi'}
								onopenchange={(open) => (openConfirm = open ? 'dpi' : openConfirm === 'dpi' ? null : openConfirm)}
								disabled={!dpiDirty || dpiLocked}
								busy={dpiBusy}
								onconfirm={saveDpi}
							/>
							{#if dpiOutcome}<p class="outcome" class:bad={!dpiOutcome.ok} role="status" in:fade={{ duration: ms(160) }}>{dpiOutcome.text}</p>{/if}
						{:else}
							<p class="hint">Changes as you drag. It isn't saved: pressing the mouse's DPI button or reconnecting it goes back to a stage.</p>
							{#if liveError}<p class="outcome bad" role="alert">{liveError}</p>{/if}
						{/if}
					</section>
				{/if}

				{#if pollOptions.length}
					<section class="card poll" aria-labelledby="poll-title">
						{#if isMixedScope}
							<div class="card-head">
								<h2 id="poll-title" class="section-title">Polling rate</h2>
								<span class="scope-tag">Saved on the device · Works without uncoil</span>
							</div>
						{:else}
							<h2 id="poll-title" class="section-title">Polling rate</h2>
						{/if}
						<p class="hint">How many times a second (Hz) the mouse reports its position to the PC. Higher is smoother but uses more CPU{device && device.connection !== 'wired' ? ' and battery' : ''}.</p>
						<fieldset disabled={pollLocked || pollBusy}>
							<Segmented label="Polling rate" options={pollOptions} value={String(poll)} onchange={(v) => (poll = Number(v))} />
						</fieldset>
						<WriteButton
							label="Save to mouse"
							summary={pollSummary}
							warning="The polling rate is saved in the mouse's own memory. Pick another rate and save again to change it back."
							snapshotKey="{deviceId}|poll|{perf?.poll_hz ?? ''}|{poll}"
							isOpen={openConfirm === 'poll'}
							onopenchange={(open) => (openConfirm = open ? 'poll' : openConfirm === 'poll' ? null : openConfirm)}
							disabled={!pollDirty || pollLocked}
							busy={pollBusy}
							onconfirm={savePoll}
						/>
						{#if pollOutcome}<p class="outcome" class:bad={!pollOutcome.ok} role="status" in:fade={{ duration: ms(160) }}>{pollOutcome.text}</p>{/if}
					</section>
				{/if}

				{#if perf?.stages && stagesMax > 0}
					<section class="card stages" aria-labelledby="stages-title">
						{#if isMixedScope}
							<div class="card-head">
								<h2 id="stages-title" class="section-title">DPI stages</h2>
								<span class="scope-tag">Saved on the device · Works without uncoil</span>
							</div>
						{:else}
							<h2 id="stages-title" class="section-title">DPI stages</h2>
						{/if}
						<p class="hint">The mouse's DPI button steps through these. The chosen stage is the one it starts on.</p>
						<fieldset disabled={dpiLocked || stagesBusy}>
							<Toggle label="Same DPI for X and Y" bind:checked={() => linked, setLinked} />
							<div class="rows" role="radiogroup" aria-label="Active stage">
								<div class="row head" class:split={!linked} aria-hidden="true">
									<span></span><span>{linked ? 'DPI' : 'X'}</span>{#if !linked}<span>Y</span>{/if}<span></span>
								</div>
								{#each stages as s, i (i)}
									<div class="row" class:split={!linked}>
										<button type="button" class="stage" role="radio" aria-checked={active === i + 1} onclick={() => (active = i + 1)}>
											<span class="dot" aria-hidden="true"></span>Stage {i + 1}
										</button>
										{#if linked}
											<input class="input num" class:bad={!valid(s.x)} type="number" aria-label="Stage {i + 1} DPI" {min} {max} step={dpiStep} value={Number.isFinite(s.x) ? s.x : ''} oninput={(e) => setStage(i, 'both', e.currentTarget.value)} />
										{:else}
											<input class="input num" class:bad={!valid(s.x)} type="number" aria-label="Stage {i + 1} DPI X" {min} {max} step={dpiStep} value={Number.isFinite(s.x) ? s.x : ''} oninput={(e) => setStage(i, 'x', e.currentTarget.value)} />
											<input class="input num" class:bad={!valid(s.y)} type="number" aria-label="Stage {i + 1} DPI Y" {min} {max} step={dpiStep} value={Number.isFinite(s.y) ? s.y : ''} oninput={(e) => setStage(i, 'y', e.currentTarget.value)} />
										{/if}
										<div class="stage-actions">
											{#if canTryStage}
												<button
													type="button"
													class="try-btn"
													aria-label={valid(s.x) && valid(s.y) ? `Try stage ${i + 1} (${fmt(s)} DPI)` : `Try stage ${i + 1}`}
													title="Try this stage live without saving"
													disabled={dpiLocked || stagesBusy || !valid(s.x) || !valid(s.y)}
													onclick={() => tryStage(s)}
												>Try</button>
											{/if}
											<button type="button" class="stage-ib" aria-label="Move stage {i + 1} up" title="Move stage up" disabled={i === 0} onclick={() => moveStage(i, -1)}><ArrowUp size={14} /></button>
											<button type="button" class="stage-ib" aria-label="Move stage {i + 1} down" title="Move stage down" disabled={i === stages.length - 1} onclick={() => moveStage(i, 1)}><ArrowDown size={14} /></button>
											<button type="button" class="remove" aria-label="Remove stage {i + 1}" title="Remove stage" disabled={stages.length <= 1} onclick={() => removeStage(i)}><X size={15} /></button>
										</div>
									</div>
								{/each}
							</div>
							<div class="stage-tools">
								<button type="button" class="btn-quiet" disabled={stages.length >= stagesMax} onclick={addStage}><Plus size={15} />Add stage</button>
								<span class="hint">{stages.length} of {stagesMax}{stagesValid ? '' : ` · each between ${min} and ${max}`}</span>
							</div>
						</fieldset>
						<WriteButton
							label="Save to mouse"
							summary={stagesSummary}
							warning="The stages are saved in the mouse's own memory, and the mouse switches to the chosen stage. Change them and save again to undo."
							snapshotKey="{deviceId}|stages|{perf.stages.active}:{perf.stages.list.map(fmt).join(',')}|{active}:{stages.map((s) => `${s.x}x${s.y}`).join(',')}"
							isOpen={openConfirm === 'stages'}
							onopenchange={(open) => (openConfirm = open ? 'stages' : openConfirm === 'stages' ? null : openConfirm)}
							disabled={!stagesDirty || !stagesValid || dpiLocked}
							busy={stagesBusy}
							onconfirm={saveStages}
						/>
						{#if stagesOutcome}<p class="outcome" class:bad={!stagesOutcome.ok} role="status" in:fade={{ duration: ms(160) }}>{stagesOutcome.text}</p>{/if}
					</section>
				{/if}

				{#if scroll && hasScroll}
					<section class="card scroll" aria-labelledby="scroll-title">
						{#if isMixedScope}
							<div class="card-head">
								<h2 id="scroll-title" class="section-title">Scroll wheel</h2>
								<span class="scope-tag">Saved on the device · Works without uncoil</span>
							</div>
						{:else}
							<h2 id="scroll-title" class="section-title">Scroll wheel</h2>
						{/if}
						<fieldset disabled={scrollLocked || scrollBusy}>
							{#if scroll.mode !== null}
								<Segmented label="Scroll mode" options={MODES} value={mode} onchange={(v) => (mode = v)} />
								<p class="hint">Tactile scrolls in steps you can feel. Free spin lets the wheel spin on by itself. The mouse's scroll mode button switches it too.</p>
							{/if}
							{#if scroll.acceleration !== null}
								<Toggle label="Acceleration" bind:checked={accel} hint="Scrolls further the faster you turn the wheel." />
							{/if}
							{#if scroll.smart_reel !== null}
								<Toggle label="Smart Reel" bind:checked={reel} hint="Switches to free spin by itself when you flick the wheel fast, and back to tactile when it slows down." />
							{/if}
						</fieldset>
						<WriteButton
							label="Save to mouse"
							summary={scrollSummary}
							warning="The scroll wheel settings are saved in the mouse's own memory. Change them back and save again to undo."
							snapshotKey="{deviceId}|scroll|{scroll.mode ?? ''}:{scroll.acceleration ?? ''}:{scroll.smart_reel ?? ''}|{JSON.stringify(scrollChanges)}"
							isOpen={openConfirm === 'scroll'}
							onopenchange={(open) => (openConfirm = open ? 'scroll' : openConfirm === 'scroll' ? null : openConfirm)}
							disabled={!scrollDirty || scrollLocked}
							busy={scrollBusy}
							onconfirm={saveScroll}
						/>
						{#if scrollOutcome}<p class="outcome" class:bad={!scrollOutcome.ok} role="status" in:fade={{ duration: ms(160) }}>{scrollOutcome.text}</p>{/if}
					</section>
				{/if}
			</div>
		{:else}
			<p class="loading-inline">Reading the mouse…</p>
		{/if}
	</Workspace>
{/if}

<style>
	.loading {
		margin: 24px 28px;
		color: var(--color-ink-3);
	}
	.loading-inline {
		margin: 0;
		color: var(--color-ink-3);
	}
	.grid {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1.15fr);
		grid-template-areas: 'live stages' 'poll stages' 'scroll stages';
		grid-template-rows: auto auto 1fr;
		gap: 16px;
		align-items: start;
		max-width: 1040px;
	}
	.live {
		grid-area: live;
	}
	.poll {
		grid-area: poll;
	}
	.stages {
		grid-area: stages;
	}
	.scroll {
		grid-area: scroll;
	}
	.card {
		display: grid;
		gap: 12px;
		padding: 18px;
		border: var(--hair);
		border-radius: var(--radius-lg);
		background: var(--color-surface);
		min-width: 0;
	}
	.card-head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 6px 10px;
	}
	.scope-tag {
		display: inline-flex;
		align-items: center;
		padding: 1px 7px;
		border: var(--hair);
		border-radius: var(--radius-sm);
		background: var(--color-raised);
		color: var(--color-ink-3);
		font-size: 11px;
		font-weight: 500;
		line-height: 16px;
		white-space: nowrap;
	}
	fieldset {
		display: grid;
		gap: 12px;
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
		transition: opacity var(--t-mid) var(--ease);
	}
	fieldset:disabled {
		opacity: 0.45;
	}
	.hint {
		margin: 0;
		color: var(--color-ink-3);
		font-size: 12px;
		line-height: 1.5;
	}
	.dpi-row {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 92px;
		gap: 14px;
		align-items: center;
	}
	.dpi-row :global(.slider.disabled) {
		opacity: 1;
	}
	.input {
		width: 100%;
		min-width: 0;
		text-align: right;
	}
	.input.bad {
		border-color: var(--color-warn);
	}
	.presets {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.preset-chip {
		height: 28px;
		padding: 0 11px;
		border: 1px solid var(--color-seam-2);
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--color-ink-2);
		font-size: 12px;
		font-weight: 500;
		transition:
			background-color var(--t-fast) var(--ease),
			border-color var(--t-fast) var(--ease),
			color var(--t-fast) var(--ease);
	}
	.preset-chip:hover:not(:disabled) {
		background: var(--color-surface-2);
		border-color: var(--color-ink-4);
		color: var(--color-ink);
	}
	.preset-chip[aria-pressed='true'] {
		border-color: var(--color-ink);
		background: var(--color-ink);
		color: var(--color-ground);
	}
	.preset-chip:focus-visible {
		outline: 2px solid var(--color-select);
		outline-offset: 2px;
	}
	.rows {
		display: grid;
		gap: 6px;
	}
	.row {
		display: grid;
		grid-template-columns: minmax(90px, 1fr) minmax(0, 96px) auto;
		gap: 8px;
		align-items: center;
	}
	.row.split {
		grid-template-columns: minmax(90px, 1fr) minmax(0, 82px) minmax(0, 82px) auto;
	}
	.row.head {
		color: var(--color-ink-3);
		font-size: 12px;
		font-weight: 500;
	}
	.row.head span:nth-child(n + 2) {
		text-align: right;
		padding-right: 10px;
	}
	.stage {
		display: flex;
		align-items: center;
		gap: 10px;
		height: 34px;
		padding: 0 10px;
		border: 0;
		border-radius: var(--radius);
		background: none;
		color: var(--color-ink-2);
		text-align: left;
		transition: background-color var(--t-mid) var(--ease);
	}
	.stage:hover:not(:disabled) {
		color: var(--color-ink);
	}
	.stage[aria-checked='true'] {
		background: var(--color-surface-2);
		color: var(--color-ink);
		font-weight: 600;
	}
	.dot {
		width: 14px;
		height: 14px;
		flex: none;
		border-radius: 50%;
		border: 1.5px solid var(--color-ink-4);
	}
	.stage[aria-checked='true'] .dot {
		border: 4.5px solid var(--color-select);
	}
	.stage-actions {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: 2px;
	}
	.try-btn {
		height: 28px;
		padding: 0 9px;
		margin-right: 4px;
		border: 1px solid var(--color-seam-2);
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--color-ink-2);
		font-size: 12px;
		font-weight: 500;
		transition:
			background-color var(--t-fast) var(--ease),
			border-color var(--t-fast) var(--ease),
			color var(--t-fast) var(--ease);
	}
	.try-btn:hover:not(:disabled) {
		background: var(--color-surface-2);
		border-color: var(--color-ink-4);
		color: var(--color-ink);
	}
	.try-btn:disabled {
		opacity: 0.35;
	}
	.try-btn:focus-visible,
	.stage-ib:focus-visible,
	.remove:focus-visible {
		outline: 2px solid var(--color-select);
		outline-offset: 1px;
	}
	.stage-ib,
	.remove {
		display: grid;
		place-items: center;
		width: 28px;
		height: 28px;
		border: 0;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--color-ink-3);
	}
	.stage-ib:hover:not(:disabled),
	.remove:hover:not(:disabled) {
		background: var(--color-surface-2);
		color: var(--color-ink);
	}
	.stage-ib:disabled,
	.remove:disabled {
		opacity: 0.3;
	}
	.stage-tools {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	.poll :global(.seg button) {
		padding: 0 4px;
	}
	.card :global(.write:has(.confirm)) {
		width: 100%;
	}
	@container view (max-width: 820px) {
		.grid {
			grid-template-columns: minmax(0, 1fr);
			grid-template-areas: 'live' 'poll' 'stages' 'scroll';
			grid-template-rows: auto;
		}
	}
</style>
