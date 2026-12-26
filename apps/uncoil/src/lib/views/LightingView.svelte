<script lang="ts">
	import { onMount } from 'svelte';
	import { fade } from 'svelte/transition';
	import { Layers, Paintbrush, Pause, Play, Redo2, RotateCcw, Undo2, X } from '@lucide/svelte';
	import { ms } from '#lib/motion.ts';
	import Workspace from '#lib/components/Workspace.svelte';
	import { pageTitle } from '#lib/pages.ts';
	import DeskPreview, { type Hit } from '#lib/components/DeskPreview.svelte';
	import EffectSettings from '#lib/components/EffectSettings.svelte';
	import EffectSwatch from '#lib/components/EffectSwatch.svelte';
	import Slider from '#lib/components/Slider.svelte';
	import Toggle from '#lib/components/Toggle.svelte';
	import { EFFECTS, effectInfo, swatchFor, type LayerKind } from '#lib/effects.ts';
	import { coverage, hasLight, lightsOf, markedOf, paint } from '#lib/masks.ts';
	import { createPreview } from '#lib/preview.svelte.ts';
	import { shortName } from '#lib/daemon.svelte.ts';
	import {
		app,
		canRedo,
		canUndo,
		installConfigUndoShortcuts,
		installFlushOnUnload,
		recordConfigChange,
		redoConfig,
		undoConfig
	} from '#lib/state.svelte.ts';
	import { moveOnDesk, resetDesk } from '#lib/desk.ts';
	import {
		baseOf,
		createEditableEffect,
		disconnectedDeviceLabel,
		dropZone,
		editFor,
		effectOn,
		effectsEqual,
		ensureZoneForEdit,
		hasCustomZone,
		hasOwnZone,
		sharedEffectFor,
		zonable,
		zoneFor,
		type Target
	} from '#lib/zones.svelte.ts';
	import type { Config, LayerEffect, Mask } from '#lib/types.ts';

	let { config, onstudio }: { config: Config; onstudio: () => void } = $props();
	const isMac = typeof navigator !== 'undefined' && /Mac/i.test(navigator.userAgent);

	const preview = createPreview(() => config);
	onMount(() => {
		const stopPreview = preview.start();
		const stopShortcuts = installConfigUndoShortcuts();
		const stopUnload = installFlushOnUnload();
		return () => {
			stopPreview();
			stopShortcuts();
			stopUnload();
		};
	});

	// ---- what is being lit: the whole desk, some devices, or picked lights ------------------------------
	let target = $state<Target>({ kind: 'desk' });
	let replacedStudio = $state(false);
	const zoned = $derived(zonable(config));
	const PC = 'openrgb:';
	/** One chip per device, OpenRGB's PC devices together as one. */
	const chips = $derived.by(() => {
		const out: { key: string; label: string; ids: string[] }[] = [];
		const pcIds: string[] = [];
		for (const d of preview.state.desk) {
			if (d.id.startsWith(PC)) pcIds.push(d.id);
			else out.push({ key: d.id, label: shortName(d.name), ids: [d.id] });
		}
		if (pcIds.length) out.push({ key: PC, label: 'PC', ids: pcIds });
		return out;
	});
	const name = (id: string) => {
		if (id.startsWith(PC)) return 'PC';
		const d = preview.state.desk.find((x) => x.id === id);
		return d ? shortName(d.name) : disconnectedDeviceLabel(id);
	};
	const chosenIds = $derived(target.kind === 'devices' ? new Set(target.ids) : new Set<string>());
	const chipOn = (ids: string[]) => ids.every((id) => chosenIds.has(id));

	// Selection is purely ephemeral: never create, mutate, or tidy zones until an actual edit happens.
	function choose(t: Target) {
		target = t;
	}
	/** A device chip or a click on the desk: choose it alone, or add / remove it with Ctrl or Shift. */
	function toggle(ids: string[], add: boolean) {
		const cur = target.kind === 'devices' ? target.ids : [];
		const on = ids.every((id) => cur.includes(id));
		let next: string[];
		if (add) next = on ? cur.filter((id) => !ids.includes(id)) : [...cur, ...ids.filter((id) => !cur.includes(id))];
		else next = on && cur.length === ids.length ? [] : [...ids];
		choose(next.length ? { kind: 'devices', ids: next } : { kind: 'desk' });
	}
	function clickDevice(id: string, add: boolean) {
		const chip = chips.find((c) => c.ids.includes(id));
		if (chip) toggle(chip.ids, add);
	}

	$effect(() => {
		if (!zoned) {
			if (replacedStudio) replacedStudio = false;
			if (target.kind !== 'desk') target = { kind: 'desk' };
		}
	});

	$effect(() => {
		if (target.kind === 'devices') {
			const live = new Set(preview.state.desk.map((d) => d.id));
			const kept = target.ids.filter((id) => live.has(id));
			if (kept.length === 0) target = { kind: 'desk' };
			else if (kept.length !== target.ids.length) target = { kind: 'devices', ids: kept };
		} else if (target.kind === 'lights' && preview.state.desk.length === 0) {
			target = { kind: 'desk' };
		}
	});

	const hasAny = (l: { mask: Mask }) => lightsOf(l.mask).length > 0;

	// ---- the effect being edited -------------------------------------------------------------------
	const zone = $derived(zoned ? zoneFor(config, target) : undefined);
	const shared = $derived(zoned ? sharedEffectFor(config, target) : null);
	const current = $derived<LayerEffect | null>(shared && !shared.mixed ? shared.effect : null);
	const targetKey = $derived(target.kind === 'devices' ? `devices:${[...target.ids].toSorted().join(',')}` : target.kind);
	const customZone = $derived(zoned && hasCustomZone(config, target));

	const effectPropGroup = (prop: string) =>
		prop === 'palette' || prop === 'color' ? 'color' : prop === 'background' || prop === 'background_color' ? 'background' : prop;

	const editableEffect = createEditableEffect(
		() => (shared && !shared.mixed ? shared.effect : null),
		() => {
			if (target.kind === 'desk') return baseOf(config);
			return ensureZoneForEdit(config, target, name)?.effect ?? null;
		},
		(prop) => {
			replacedStudio = false;
			recordConfigChange(`lighting:${targetKey}:${effectPropGroup(prop)}`);
		}
	);

	// Breakdown for the mixed-effects panel: readable without colour via label + effect name.
	const mixedItems = $derived.by(() => {
		if (!shared?.mixed || target.kind !== 'devices') return [];
		const out: { key: string; label: string; effect: LayerEffect; effectLabel: string }[] = [];
		const seenPc = new Set<string>();
		for (const id of target.ids) {
			if (id.startsWith(PC)) {
				const pcKey = PC;
				if (seenPc.has(pcKey)) continue;
				seenPc.add(pcKey);
				const pcIds = target.ids.filter((x) => x.startsWith(PC));
				const eff = effectOn(config, pcIds[0]);
				const pcMixed = pcIds.some((x) => !effectsEqual(effectOn(config, x), eff));
				out.push({ key: pcKey, label: 'PC', effect: eff, effectLabel: pcMixed ? 'Mixed effects' : (effectInfo(eff.kind)?.label ?? eff.kind) });
				continue;
			}
			const eff = effectOn(config, id);
			out.push({ key: id, label: name(id), effect: eff, effectLabel: effectInfo(eff.kind)?.label ?? eff.kind });
		}
		return out;
	});

	// Remember each effect's settings while you flip between them.
	const remembered = new Map<LayerKind, LayerEffect>();
	function setKind(kind: LayerKind) {
		if (!zoned) {
			// A Studio composition: picking an effect replaces it, with an inline Undo banner.
			recordConfigChange();
			config.effect = structuredClone(remembered.get(kind) ?? effectInfo(kind)!.make());
			target = { kind: 'desk' };
			replacedStudio = true;
			return;
		}
		if (shared && !shared.mixed && shared.effect.kind === kind) return;
		replacedStudio = false;
		recordConfigChange();
		if (shared && !shared.mixed) {
			remembered.set(shared.effect.kind, structuredClone($state.snapshot(shared.effect)) as LayerEffect);
		}
		editFor(config, target, name).set(structuredClone(remembered.get(kind) ?? effectInfo(kind)!.make()));
	}

	// Picking lights: click or drag across any devices; the first light decides add or remove.
	let paintAdds = true;
	function pick(h: Hit, phase: 'start' | 'move') {
		if (phase === 'start') {
			replacedStudio = false;
			recordConfigChange('lighting:pick-lights');
			const z = ensureZoneForEdit(config, { kind: 'lights' }, name);
			if (!z) return;
			paintAdds = !hasLight(z.mask, [h.device, h.shape]);
			z.mask = paint(z.mask, [h.device, h.shape], paintAdds);
			return;
		}
		const z = zoneFor(config, { kind: 'lights' });
		if (!z) return;
		z.mask = paint(z.mask, [h.device, h.shape], paintAdds);
	}
	const marked = $derived(target.kind === 'lights' && zone ? markedOf(zone.mask) : undefined);

	const liveIds = $derived(new Set(app.status?.devices.map((d) => d.id) ?? []));
	const away = $derived(new Set(app.status ? preview.state.desk.filter((d) => !liveIds.has(d.id) && !d.id.startsWith(PC)).map((d) => d.id) : []));
	const info = $derived(current ? effectInfo(current.kind) : null);
	const needsKeys = $derived(preview.needs('keys'));
	const where = $derived.by(() => {
		if (target.kind === 'desk') return 'On the whole desk';
		if (target.kind === 'lights') {
			return zone && hasAny(zone)
				? coverage(zone.mask, name).replace(/^./, (c) => c.toUpperCase())
				: 'No lights picked yet: click or drag on the desk';
		}
		const label = `On ${[...new Set(target.ids.map(name))].join(', ')}`;
		return !customZone && !shared?.mixed ? `${label} · Follows the desk` : label;
	});
	const panelKey = $derived(!zoned ? 'studio' : shared?.mixed ? 'mixed' : `${current?.kind ?? 'none'}/${targetKey}`);
	const pct = (v: number) => `${Math.round(v)}%`;

	function handleDropZone() {
		replacedStudio = false;
		recordConfigChange();
		dropZone(config, target, name);
		target = { kind: 'desk' };
	}
	function handleMove(ids: string[], dx: number, dy: number) {
		if (!dx && !dy) return;
		replacedStudio = false;
		recordConfigChange(`desk-move:${ids.join(',')}`);
		moveOnDesk(config, preview.state.desk, ids, dx, dy);
	}
	function handleResetArrangement() {
		if (!Object.keys(config.desk ?? {}).length) return;
		replacedStudio = false;
		recordConfigChange();
		resetDesk(config);
	}
	function handleUndo() {
		if (undoConfig()) replacedStudio = false;
	}
	function handleRedo() {
		if (redoConfig()) replacedStudio = false;
	}
</script>

<Workspace title={pageTitle('lighting')} subtitle="One effect across your desk, or a different one per device. Changes apply as you make them." panelLabel="Effect settings">
	{#snippet tools()}
		{#if target.kind === 'lights'}
			<span class="hint">Click or drag on the desk to pick lights</span>
		{/if}
		<div class="history-tools" role="group" aria-label="Edit history">
			<button class="btn-quiet history-btn" type="button" disabled={!canUndo()} title={isMac ? 'Undo (⌘Z)' : 'Undo (Ctrl+Z)'} onclick={handleUndo}>
				<Undo2 size={14} />Undo
			</button>
			<button class="btn-quiet history-btn" type="button" disabled={!canRedo()} title={isMac ? 'Redo (⇧⌘Z)' : 'Redo (Ctrl+Shift+Z)'} onclick={handleRedo}>
				<Redo2 size={14} />Redo
			</button>
		</div>
		<button class="btn-quiet" type="button" aria-pressed={preview.state.paused} onclick={() => (preview.state.paused = !preview.state.paused)}>
			{#if preview.state.paused}<Play size={14} />Play preview{:else}<Pause size={14} />Pause preview{/if}
		</button>
	{/snippet}

	<div class="stage-desk">
		<DeskPreview
			desk={preview.state.desk}
			colors={preview.state.colors}
			{away}
			{marked}
			chosen={chosenIds}
			onpick={zoned && target.kind === 'lights' ? pick : undefined}
			ondevice={zoned && target.kind !== 'lights' ? clickDevice : undefined}
			pickLabel={target.kind === 'lights' ? 'Your desk. Click or drag to pick lights.' : `Your desk. Click a device to give it its own effect; ${isMac ? 'Cmd-click' : 'Ctrl-click'} to add another.`}
			onmove={handleMove}
			onreset={handleResetArrangement}
		/>
	</div>

	{#if zoned}
		<div class="zones" role="group" aria-label="What the effect lights">
			<button type="button" class="chip" aria-pressed={target.kind === 'desk'} onclick={() => choose({ kind: 'desk' })}>
				<span class="dot" style:background={swatchFor(baseOf(config))}></span>Whole desk
			</button>
			{#each chips as c (c.key)}
				{@const own = c.ids.some((id) => hasOwnZone(config, id))}
				{@const chipMixed = c.ids.length > 1 && c.ids.some((id) => !effectsEqual(effectOn(config, id), effectOn(config, c.ids[0])))}
				<button
					type="button"
					class="chip"
					aria-pressed={chipOn(c.ids)}
					onclick={(e) => toggle(c.ids, e.ctrlKey || e.shiftKey || e.metaKey)}
					title={chipMixed ? `${c.label} uses mixed effects` : own ? `${c.label} has its own effect` : `${c.label} follows the desk`}
				>
					<span class="dot" class:follows={!own} class:mixed-dot={chipMixed} style:background={chipMixed ? undefined : swatchFor(effectOn(config, c.ids[0]))}></span>{c.label}
				</button>
			{/each}
			{#if preview.state.desk.length > 0}
				<button type="button" class="chip" aria-pressed={target.kind === 'lights'} onclick={() => choose(target.kind === 'lights' ? { kind: 'desk' } : { kind: 'lights' })}>
					<Paintbrush size={13} />Pick lights
				</button>
				<span class="hint zones-hint">Or click a device on the desk; {isMac ? 'Cmd-click' : 'Ctrl-click'} to choose several</span>
			{/if}
		</div>
	{/if}

	{#if replacedStudio}
		<div class="notice-banner" role="status" in:fade={{ duration: ms(140) }}>
			<span>Replaced Studio composition · <button type="button" class="inline-link" onclick={handleUndo}>Undo</button></span>
			<button type="button" class="banner-close" aria-label="Dismiss notice" onclick={() => (replacedStudio = false)}>
				<X size={14} />
			</button>
		</div>
	{/if}

	<section aria-labelledby="effect-title">
		<h2 id="effect-title" class="section-title">Effect</h2>
		<div class="cards" role="radiogroup" aria-labelledby="effect-title">
			{#each EFFECTS as e (e.kind)}
				{@const shown = current?.kind === e.kind ? current : (remembered.get(e.kind) ?? e.make())}
				<button type="button" class="card" role="radio" aria-checked={current?.kind === e.kind} title={e.note} onclick={() => setKind(e.kind)}>
					<span class="swatch"><EffectSwatch effect={shown} /></span>
					<span class="name">{e.label}</span>
					<span class="note">{e.note}</span>
				</button>
			{/each}
			<button type="button" class="card studio" role="radio" aria-checked={!zoned} onclick={onstudio}>
				<span class="swatch studio-swatch"><Layers size={22} strokeWidth={1.6} /></span>
				<span class="name">Studio</span>
				<span class="note">Layer effects and paint lights yourself</span>
			</button>
		</div>
	</section>

	{#snippet panel()}
		{#key panelKey}
			<div class="settings" in:fade={{ duration: ms(160) }}>
				{#if !zoned}
					<h2 class="section-title">Studio</h2>
					<p class="note">Your desk is running a layered Studio composition{config.effect.kind === 'studio' ? ` with ${config.effect.layers.length} ${config.effect.layers.length === 1 ? 'layer' : 'layers'}` : ''}. Pick an effect on the left to replace it, or keep editing it.</p>
					<button type="button" class="btn" onclick={onstudio}><Layers size={14} />Open Studio</button>
				{:else if shared?.mixed}
					<div class="head">
						<h2 class="section-title">Mixed effects</h2>
						<p class="where">{where}</p>
					</div>
					<p class="note">These devices use different effects. Pick an effect on the left to apply it to all of them.</p>
					<ul class="mixed-list" aria-label="Effects on selected devices">
						{#each mixedItems as item (item.key)}
							<li>
								<span class="dot" class:mixed-dot={item.effectLabel === 'Mixed effects'} style:background={item.effectLabel === 'Mixed effects' ? undefined : swatchFor(item.effect)}></span>
								<span class="mixed-name">{item.label}</span>
								<span class="mixed-effect">{item.effectLabel}</span>
							</li>
						{/each}
					</ul>
					{#if customZone}
						<button type="button" class="btn-quiet" onclick={handleDropZone}>
							<RotateCcw size={14} />Use the desk's effect
						</button>
					{/if}
				{:else if current}
					<div class="head">
						<h2 class="section-title">{info?.label}</h2>
						<p class="where">{where}</p>
					</div>
					<EffectSettings effect={editableEffect} />
					{#if needsKeys}
						<Toggle label="Simulate typing in the preview" bind:checked={preview.state.simulateTyping} />
					{/if}
					{#if target.kind !== 'desk' && customZone}
						<button type="button" class="btn-quiet" onclick={handleDropZone}>
							<RotateCcw size={14} />{target.kind === 'lights' ? 'Drop the picked lights' : "Use the desk's effect"}
						</button>
					{/if}
				{/if}
				{#if config.effect.kind !== 'off'}
					<div class="divider"></div>
					<Slider
						label="Brightness"
						min={0}
						max={100}
						bind:value={() => Math.round(config.brightness * 100), (v) => {
							const next = v / 100;
							if (next === config.brightness) return;
							replacedStudio = false;
							recordConfigChange('lighting:brightness');
							config.brightness = next;
						}}
						format={pct}
					/>
					<Slider
						label="Saturation"
						min={0}
						max={100}
						bind:value={() => Math.round(config.saturation * 100), (v) => {
							const next = v / 100;
							if (next === config.saturation) return;
							replacedStudio = false;
							recordConfigChange('lighting:saturation');
							config.saturation = next;
						}}
						format={pct}
						ends={['White', 'Vivid']}
					/>
				{/if}
			</div>
		{/key}
	{/snippet}
</Workspace>

<style>
	/* The desk's own proportions (mat plus margin), so there is no empty band above or below it. */
	.stage-desk {
		width: 100%;
		aspect-ratio: 2.56;
		max-height: 40vh;
	}
	section {
		display: grid;
		gap: 10px;
	}
	.hint {
		color: var(--color-ink-3);
		font-size: 12px;
	}
	.history-tools {
		display: inline-flex;
		align-items: center;
		gap: 4px;
	}
	.history-btn {
		padding: 0 10px;
		font-size: 12px;
	}
	.zones {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
	}
	.zones-hint {
		margin-left: 6px;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 7px;
		height: 30px;
		padding: 0 12px 0 9px;
		border: 1px solid var(--color-seam-2);
		border-radius: 999px;
		background: var(--color-surface);
		font-weight: 500;
		transition:
			background-color var(--t-mid) var(--ease),
			border-color var(--t-mid) var(--ease);
	}
	.chip:hover {
		background: var(--color-surface-2);
	}
	.chip[aria-pressed='true'] {
		border-color: var(--color-select);
		box-shadow: inset 0 0 0 1px var(--color-select);
	}
	/* a gel chip: the effect this device shows; faded when it just follows the desk */
	.dot {
		width: 10px;
		height: 14px;
		border-radius: 2px;
		box-shadow: inset 0 0 0 1px rgb(0 0 0 / 0.15);
		flex: none;
	}
	.dot.follows {
		opacity: 0.45;
	}
	.dot.mixed-dot {
		background: repeating-linear-gradient(180deg, var(--color-ink-3) 0 3px, var(--color-surface-2) 3px 6px);
	}
	.notice-banner {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		padding: 8px 10px 8px 14px;
		border: var(--hair-strong);
		border-radius: var(--radius);
		background: var(--color-surface);
		color: var(--color-ink-2);
		font-size: 12.5px;
	}
	.inline-link {
		border: 0;
		padding: 0;
		background: none;
		color: var(--color-ink);
		font-weight: 600;
		text-decoration: underline;
		text-underline-offset: 2px;
	}
	.inline-link:hover {
		opacity: 0.78;
	}
	.banner-close {
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		border: 0;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--color-ink-3);
	}
	.banner-close:hover {
		background: var(--color-surface-2);
		color: var(--color-ink);
	}
	.cards {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(128px, 1fr));
		gap: 8px;
	}
	.card {
		display: grid;
		align-content: start;
		gap: 2px;
		padding: 6px 6px 9px;
		border: 1px solid var(--color-seam);
		border-radius: var(--radius-lg);
		background: var(--color-surface);
		text-align: left;
		transition:
			border-color var(--t-mid) var(--ease),
			box-shadow var(--t-mid) var(--ease);
	}
	.card:hover {
		border-color: var(--color-seam-2);
	}
	.card[aria-checked='true'] {
		border-color: var(--color-select);
		box-shadow: inset 0 0 0 1px var(--color-select);
	}
	.swatch {
		display: block;
		height: 44px;
		margin-bottom: 5px;
		border-radius: var(--radius-sm);
	}
	.studio-swatch {
		display: grid;
		place-items: center;
		background: var(--color-surface-2);
		color: var(--color-ink-2);
	}
	.name {
		padding: 0 3px;
		font-weight: 600;
	}
	.note {
		padding: 0 3px;
		color: var(--color-ink-3);
		font-size: 11.5px;
		line-height: 1.35;
	}
	.settings {
		display: grid;
		gap: 18px;
	}
	.settings > .note {
		padding: 0;
		font-size: 12px;
	}
	.head {
		display: grid;
		gap: 2px;
	}
	.where {
		margin: 0;
		color: var(--color-ink-3);
		font-size: 12px;
	}
	.mixed-list {
		display: grid;
		gap: 6px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.mixed-list li {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 7px 10px;
		border: var(--hair);
		border-radius: var(--radius);
		background: var(--color-surface);
		font-size: 12px;
	}
	.mixed-name {
		font-weight: 600;
		color: var(--color-ink);
		margin-right: auto;
	}
	.mixed-effect {
		color: var(--color-ink-3);
	}
	.divider {
		height: 1px;
		background: var(--color-seam);
	}
</style>
