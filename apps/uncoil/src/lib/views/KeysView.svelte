<script lang="ts">
	import { onMount, tick, untrack } from 'svelte';
	import { fade } from 'svelte/transition';
	import { Keyboard as KeyboardIcon, Search } from '@lucide/svelte';
	import Workspace from '#lib/components/Workspace.svelte';
	import { pageTitle } from '#lib/pages.ts';
	import Segmented from '#lib/components/Segmented.svelte';
	import WriteButton from '#lib/components/WriteButton.svelte';
	import PipeUnavailable from '#lib/components/PipeUnavailable.svelte';
	import Keyboard, { legendFor, type Cap } from '#lib/components/Keyboard.svelte';
	import MouseDiagram from '#lib/components/MouseDiagram.svelte';
	import GenericMouse from '#lib/components/GenericMouse.svelte';
	import { mouseArt } from '#lib/art/mice.ts';
	import CheckNotice from '#lib/components/CheckNotice.svelte';
	import { daemon, getDesk } from '#lib/api.ts';
	import { pipe, loadDevices, errorText, experimentalBadge } from '#lib/daemon.svelte.ts';
	import { deskSources } from '#lib/state.svelte.ts';
	import { locked } from '#lib/checks.ts';
	import {
		GEL_NAMES,
		KEY_GROUPS,
		MACRO_MODES,
		MODIFIERS,
		MOUSE_BUTTONS,
		actionName,
		describeFunction,
		gelFor,
		keyTitle,
		modifierFromCode,
		orderModifiers,
		parseSpec,
		searchAliasesFor,
		shortLabel,
		toSpec,
		usageFromCode,
		type Gel,
		type Mapping
	} from '#lib/keys.ts';
	import { ms } from '#lib/motion.ts';
	import type { Capabilities, Config, DeskDevice, FeatureCheck, KeyMapping, Layer, MacroList, WriteResult } from '#lib/types.ts';

	let { config, deviceId }: { config: Config; deviceId: string } = $props();

	let desk = $state<DeskDevice[]>([]);
	let layer = $state<Layer>('hypershift');
	let caps = $state<Capabilities | null>(null);
	let rows = $state<KeyMapping[]>([]);
	let normal = $state<KeyMapping[]>([]);
	let loading = $state(false);
	let loadError = $state<string | null>(null);
	let selectedId = $state<number | null>(null);

	let deskLoaded = $state(false);
	onMount(() => {
		if (!pipe.loaded) loadDevices();
	});
	// Pass what is connected: an experimental keyboard only joins the desk (and gets a drawing) when connected.
	const deskKey = $derived(deskSources().key);
	$effect(() => {
		deskKey;
		const src = untrack(deskSources);
		const cfg = untrack(() => $state.snapshot(config)) as Config;
		getDesk(cfg, src.connected, src.external)
			.then((d) => (desk = d))
			.catch(() => {})
			.finally(() => (deskLoaded = true));
	});

	const device = $derived(pipe.devices.find((d) => d.id === deviceId) ?? null);
	const isMouse = $derived(device?.kind === 'mouse');
	const word = $derived(isMouse ? 'mouse' : 'keyboard');

	async function load(id: string, l: Layer) {
		loading = true;
		loadError = null;
		try {
			// Capabilities first: some devices (most mice without a Hypershift button) only have the normal layer.
			const c = caps?.id === id ? caps : await daemon<Capabilities>('capabilities', id);
			if (!c.keymap_layers.includes(l)) {
				caps = c;
				layer = c.keymap_layers[0] ?? 'normal';
				return;
			}
			const [r, n] = await Promise.all([
				daemon<KeyMapping[]>('keymap.dump', id, { layer: l }),
				l === 'normal' ? Promise.resolve(null) : daemon<KeyMapping[]>('keymap.dump', id, { layer: 'normal' })
			]);
			if (l !== layer) return;
			caps = c;
			rows = r;
			normal = n ?? r;
			if (!r.some((k) => k.key === selectedId)) selectedId = (r.find((k) => k.name === 'P') ?? r[0])?.key ?? null;
		} catch (e) {
			loadError = errorText(e);
		} finally {
			loading = false;
		}
	}
	// Only the device and the layer reload the keymap: tracking `caps` (read inside load) dumped it twice on
	// open and again after a check run, which reset the unsaved draft.
	const present = $derived(!!device);
	$effect(() => {
		const id = deviceId;
		const l = layer;
		if (present) untrack(() => load(id, l));
	});

	const selected = $derived(rows.find((k) => k.key === selectedId) ?? null);
	const normalById = $derived(new Map(normal.map((k) => [k.key, k.function])));
	/** Does this key do something other than its normal job on the layer shown? */
	const changed = (k: KeyMapping) => (layer === 'normal' ? /^(razer|media|macro|off|power|profile|dpi|lighting|shortcut)\b/.test(k.function) : normalById.get(k.key) !== k.function);
	const gelOf = (k: KeyMapping): Gel | null => gelFor(k.function, changed(k), deviceId);
	const action = (k: { function: string; description: string }) => {
		const m = parseSpec(k.function);
		const text = actionName(k.function, k.description, deviceId);
		const name = m.type === 'macro' ? macros.find((x) => x.id === m.id)?.name : undefined;
		return name ? text.replace(/macro \d+/, `“${name}”`) : text;
	};

	/** The macros stored in the device, to pick from. A device that can't list them offers none. */
	let macros = $state<MacroList['macros']>([]);
	$effect(() => {
		const id = deviceId;
		if (!device?.features.includes('macros')) {
			macros = [];
			return;
		}
		daemon<MacroList>('macro.list', id)
			.then((l) => (macros = l.macros))
			.catch(() => (macros = []));
	});
	const layers = $derived(caps?.keymap_layers ?? ['normal', 'hypershift']);

	// Experimental devices: remapping stays off until the read-only keymap check passes.
	const isLocked = $derived(locked(caps, 'keymap'));
	const onchecks = (checks: FeatureCheck[]) => caps && (caps = { ...caps, checks });

	/** Mice traced from their product photo get their own drawing; every other mouse gets the plain one. */
	const art = $derived(mouseArt(deviceId));
	const changes = $derived(rows.filter((k) => gelOf(k)));

	// Keycaps for the drawing, keyed by the layout's shape names (the keymap's LED names).
	const board = $derived(desk.find((d) => d.id === deviceId && d.kind === 'keyboard') ?? null);
	const keyByLed = $derived(new Map((caps?.keys ?? []).filter((k) => k.led).map((k) => [k.led!, k.id])));
	const ledById = $derived(new Map((caps?.keys ?? []).filter((k) => k.led).map((k) => [k.id, k.led!])));
	const capMap = $derived.by(() => {
		const m = new Map<string, Cap>();
		const byId = new Map(rows.map((k) => [k.key, k]));
		for (const s of board?.shapes ?? []) {
			if (!s.is_key) continue;
			const id = keyByLed.get(s.name);
			const k = id !== undefined ? byId.get(id) : undefined;
			if (!k) {
				m.set(s.name, { fixed: true });
				continue;
			}
			const gel = gelOf(k);
			m.set(s.name, { sub: gel ? shortLabel(k.function, deviceId) : undefined, gel: gel ?? undefined, label: `${legendFor(s.name) || 'Space'}: ${k.description}` });
		}
		return m;
	});
	// Mouse: every button as a region on the drawing.
	const mouseRegions = $derived(new Map(rows.map((k) => [k.name, { name: k.name, label: `${keyTitle(k.name)}: ${action(k)}`, gel: gelOf(k), selected: k.key === selectedId }])));
	const unit = $derived(isMouse ? ['button', 'buttons'] : ['key', 'keys']);

	const keyName = (k: KeyMapping) => {
		const led = ledById.get(k.key);
		return led ? legendFor(led) || 'Space' : keyTitle(k.name);
	};

	// ---- editor -------------------------------------------------------------------------------------
	const pickerId = $props.id();
	let draft = $state<Mapping>({ type: 'off' });
	$effect(() => {
		if (selected) draft = parseSpec(selected.function);
	});
	const draftSpec = $derived(toSpec(draft));
	const dirty = $derived(
		!!selected &&
			draft.type !== 'other' &&
			!(draft.type === 'key' && draft.key === 'NONE' && draft.mods.length === 0) &&
			draftSpec !== selected.function
	);

	const macroSpec = (id: number) => toSpec({ type: 'macro', id, mode: 3, times: 1 });
	type Option = { spec: string; label: string; group: string; aliases: string[] };
	const OPTIONS = $derived.by<Option[]>(() => {
		const seen = new Set<string>();
		const out: Option[] = [];
		const add = (spec: string, label: string, group: string, extraAliases: string[] = []) => {
			if (seen.has(spec)) return;
			seen.add(spec);
			const aliases = [...new Set([...searchAliasesFor(spec), ...extraAliases])];
			out.push({ spec, label, group, aliases });
		};
		add('key PRINT_SCREEN', 'Print screen', 'Common');
		add('key MUTE', 'Mute', 'Common');
		add('key VOLUME_UP', 'Volume up', 'Common');
		add('key VOLUME_DOWN', 'Volume down', 'Common');
		add('off', 'Do nothing', 'Common');
		for (const m of macros) add(macroSpec(m.id), m.name || `Macro ${m.id}`, 'Macros');
		for (const m of MODIFIERS) add(`key +${m.spec}`, m.fullLabel, 'Modifiers', m.aliases);
		for (const b of MOUSE_BUTTONS) add(`button ${b.value}`, b.label, 'Mouse');
		for (const g of KEY_GROUPS) {
			for (const k of g.keys) {
				const spec = `key ${k}`;
				add(spec, describeFunction(spec), g.label);
			}
		}
		return out;
	});
	let query = $state('');
	const filtered = $derived.by(() => {
		const q = query.trim().toLowerCase();
		const list = q
			? OPTIONS.filter(
					(o) =>
						o.label.toLowerCase().includes(q) ||
						o.spec.toLowerCase().includes(q) ||
						o.aliases.some((a) => a.includes(q))
				)
			: OPTIONS;
		const groups = new Map<string, Option[]>();
		for (const o of list) groups.set(o.group, [...(groups.get(o.group) ?? []), o]);
		return [...groups];
	});
	const flatOptions = $derived(filtered.flatMap(([, opts]) => opts));
	const flatIndexBySpec = $derived(new Map(flatOptions.map((o, i) => [o.spec, i])));
	let activeIndex = $state(-1);
	let optionEls: (HTMLButtonElement | undefined)[] = [];
	let searchEl: HTMLInputElement | undefined = $state();

	$effect(() => {
		void selectedId;
		const q = query.trim();
		activeIndex = q && flatOptions.length > 0 ? 0 : -1;
	});

	function moveActive(next: number, focusOption = false) {
		const n = flatOptions.length;
		if (!n) {
			activeIndex = -1;
			return;
		}
		const idx = ((next % n) + n) % n;
		activeIndex = idx;
		const el = optionEls[idx];
		el?.scrollIntoView({ block: 'nearest' });
		if (focusOption) el?.focus();
	}

	function onSearchKeydown(e: KeyboardEvent) {
		switch (e.key) {
			case 'ArrowDown':
				e.preventDefault();
				moveActive(activeIndex < 0 ? 0 : activeIndex + 1);
				break;
			case 'ArrowUp':
				e.preventDefault();
				moveActive(activeIndex <= 0 ? flatOptions.length - 1 : activeIndex - 1);
				break;
			case 'Enter':
				if (activeIndex >= 0 && flatOptions[activeIndex]) {
					e.preventDefault();
					choose(flatOptions[activeIndex].spec);
				}
				break;
			case 'Escape':
				if (query) {
					e.preventDefault();
					query = '';
					activeIndex = -1;
				} else if (activeIndex >= 0) {
					e.preventDefault();
					activeIndex = -1;
				}
				break;
		}
	}

	function onOptionKeydown(e: KeyboardEvent, idx: number) {
		switch (e.key) {
			case 'ArrowDown':
				e.preventDefault();
				moveActive(idx + 1, true);
				break;
			case 'ArrowUp':
				e.preventDefault();
				moveActive(idx - 1, true);
				break;
			case 'Home':
				e.preventDefault();
				moveActive(0, true);
				break;
			case 'End':
				e.preventDefault();
				moveActive(flatOptions.length - 1, true);
				break;
			case 'Enter':
				e.preventDefault();
				if (flatOptions[idx]) choose(flatOptions[idx].spec);
				break;
			case 'Escape':
				e.preventDefault();
				activeIndex = -1;
				searchEl?.focus();
				break;
		}
	}

	const draftBase = $derived(
		draft.type === 'key' && draft.key === 'NONE' && draft.mods.length === 1
			? `key +${draft.mods[0]}`
			: draft.type === 'key'
				? `key ${draft.key}`
				: draft.type === 'macro'
					? macroSpec(draft.id)
					: toSpec(draft)
	);
	function choose(spec: string) {
		const m = parseSpec(spec);
		if (m.type === 'key' && m.key === 'NONE') {
			draft = m;
		} else if (m.type === 'key' && draft.type === 'key' && draft.key !== 'NONE') {
			draft = { ...m, mods: draft.mods };
		} else {
			draft = m;
		}
	}
	function toggleMod(spec: string) {
		if (draft.type !== 'key') return;
		const nextMods = orderModifiers(draft.mods.includes(spec) ? draft.mods.filter((x) => x !== spec) : [...draft.mods, spec]);
		if (draft.key === 'NONE' && nextMods.length === 0) return;
		draft = { ...draft, mods: nextMods };
	}

	// ---- opt-in local shortcut capture (no background listening) -----------------------------------
	let capturing = $state(false);
	let heldMods = $state<string[]>([]);
	let captureError = $state<string | null>(null);
	let captureBtnEl = $state<HTMLButtonElement | undefined>(undefined);
	let captureBoxEl = $state<HTMLDivElement | undefined>(undefined);

	function startCapture() {
		if (isLocked || loading || busy || !present) return;
		captureError = null;
		heldMods = [];
		capturing = true;
		tick().then(() => captureBoxEl?.focus());
	}
	function stopCapture(restoreFocus = false) {
		capturing = false;
		heldMods = [];
		captureError = null;
		if (restoreFocus) tick().then(() => captureBtnEl?.focus());
	}

	const heldModPrompt = $derived(
		heldMods.map((spec) => MODIFIERS.find((m) => m.spec === spec)?.label ?? spec).join(' + ')
	);

	// Auto-disarm capture on device/key/layer/state switch.
	$effect(() => {
		void deviceId;
		void selectedId;
		void layer;
		void isLocked;
		void loading;
		void busy;
		untrack(() => {
			if (capturing) {
				capturing = false;
				heldMods = [];
				captureError = null;
			}
		});
	});

	// Attach window listeners strictly while armed, and clear immediately on Esc/blur/disarm/unmount.
	$effect(() => {
		if (!capturing) return;
		const onKeyDown = (e: KeyboardEvent) => {
			e.preventDefault();
			e.stopPropagation();
			e.stopImmediatePropagation();
			if (e.repeat) return;
			if (e.code === 'Escape') {
				stopCapture(true);
				return;
			}
			const mod = modifierFromCode(e.code);
			if (mod) {
				if (!heldMods.includes(mod)) heldMods = orderModifiers([...heldMods, mod]);
				captureError = null;
				return;
			}
			const usage = usageFromCode(e.code);
			if (!usage) {
				captureError = 'That key cannot be mapped here. Press another key or Esc to cancel.';
				return;
			}
			const activeMods = new Set<string>();
			for (const m of heldMods) {
				if ((m === 'lctrl' || m === 'rctrl') && e.ctrlKey) activeMods.add(m);
				if ((m === 'lshift' || m === 'rshift') && e.shiftKey) activeMods.add(m);
				if ((m === 'lalt' || m === 'ralt') && e.altKey) activeMods.add(m);
				if ((m === 'lwin' || m === 'rwin') && e.metaKey) activeMods.add(m);
			}
			if (e.ctrlKey && !activeMods.has('lctrl') && !activeMods.has('rctrl')) activeMods.add('lctrl');
			if (e.shiftKey && !activeMods.has('lshift') && !activeMods.has('rshift')) activeMods.add('lshift');
			if (e.altKey && !activeMods.has('lalt') && !activeMods.has('ralt')) activeMods.add('lalt');
			if (e.metaKey && !activeMods.has('lwin') && !activeMods.has('rwin')) activeMods.add('lwin');
			draft = { type: 'key', key: usage, mods: orderModifiers(activeMods) };
			stopCapture(true);
		};
		const onKeyUp = (e: KeyboardEvent) => {
			const mod = modifierFromCode(e.code);
			if (mod && heldMods.includes(mod)) {
				heldMods = heldMods.filter((x) => x !== mod);
			}
		};
		const onBlur = () => stopCapture(false);
		window.addEventListener('keydown', onKeyDown, { capture: true });
		window.addEventListener('keyup', onKeyUp, { capture: true });
		window.addEventListener('blur', onBlur);
		return () => {
			window.removeEventListener('keydown', onKeyDown, { capture: true });
			window.removeEventListener('keyup', onKeyUp, { capture: true });
			window.removeEventListener('blur', onBlur);
		};
	});

	let busy = $state(false);
	let outcome = $state<{ ok: boolean; text: string } | null>(null);
	$effect(() => {
		void selectedId;
		void layer;
		outcome = null;
		query = '';
	});

	async function write(cmd: 'keymap.set' | 'keymap.reset') {
		if (!selected) return;
		busy = true;
		outcome = null;
		try {
			const args: Record<string, unknown> = { key: `#${selected.key}`, layer, write: true };
			if (cmd === 'keymap.set') args.function = draftSpec;
			const r = await daemon<WriteResult<KeyMapping>>(cmd, deviceId, args);
			rows = rows.map((k) => (k.key === r.after.key ? r.after : k));
			if (layer === 'normal') normal = rows;
			outcome = r.unchanged
				? { ok: true, text: 'It was already set that way.' }
				: r.verified
					? { ok: true, text: `Saved. The ${word} reads back: ${action(r.after)}.` }
					: { ok: false, text: `Saved, but the ${word} reads back: ${action(r.after)}.` };
		} catch (e) {
			outcome = { ok: false, text: errorText(e) };
		} finally {
			busy = false;
		}
	}

	const layerOptions = $derived([
		{ value: 'normal' as const, label: 'Normal' },
		{ value: 'hypershift' as const, label: isMouse ? 'With Hypershift held' : 'With Fn held' }
	]);
</script>

{#if !pipe.loaded}
	<p class="loading">Connecting to the engine…</p>
{:else if pipe.unreachable || !device}
	<PipeUnavailable page={isMouse ? 'buttons' : 'keys'} unreachable={pipe.unreachable} />
{:else}
	<Workspace title={pageTitle(isMouse ? 'buttons' : 'keys')} badge={experimentalBadge(deviceId)} subtitle="Changes are saved in the {word} itself, so they keep working without uncoil." panelLabel={isMouse ? 'Selected button' : 'Selected key'}>
		{#snippet tools()}
			{#if layers.length > 1}
				<div class="layer"><Segmented label="Layer" options={layerOptions} value={layer} onchange={(v) => (layer = v)} /></div>
			{/if}
		{/snippet}

		<div class="map" aria-busy={loading}>
			{#if loadError}
				<p class="outcome bad" role="alert">{loadError}</p>
			{:else if !isMouse}
				{#if board && caps}
					<Keyboard device={board} caps={capMap} selected={selectedId !== null ? (ledById.get(selectedId) ?? null) : null} onselect={(led) => keyByLed.has(led) && (selectedId = keyByLed.get(led)!)} />
				{:else if deskLoaded && caps}
					<div class="keylist-wrap">
						<p class="note">No drawing of this keyboard yet. Pick a key from the list.</p>
						<div class="buttons keylist" role="listbox" aria-label="Keys">
							{#each rows as k (k.key)}
								{@const gel = gelOf(k)}
								<button type="button" role="option" aria-selected={k.key === selectedId} onclick={() => (selectedId = k.key)}>
									<span class="bname">{keyName(k)}</span>
									<span class="bdesc">{action(k)}</span>
									{#if gel}<span class="gel" style:background="var(--color-gel-{gel})" title={GEL_NAMES[gel]}></span>{/if}
								</button>
							{/each}
						</div>
					</div>
				{:else}
					<p class="note">Loading the keyboard…</p>
				{/if}
			{:else}
				<div class="mouse-stage">
				{#if art}
					<MouseDiagram {art} regions={mouseRegions} onselect={(name) => (selectedId = rows.find((k) => k.name === name)?.key ?? selectedId)} />
				{:else}
					<GenericMouse regions={mouseRegions} onselect={(name) => (selectedId = rows.find((k) => k.name === name)?.key ?? selectedId)} />
				{/if}
				<div class="buttons" role="listbox" aria-label="Mouse buttons">
					{#each rows as k (k.key)}
						{@const gel = gelOf(k)}
						<button type="button" role="option" aria-selected={k.key === selectedId} onclick={() => (selectedId = k.key)}>
							<span class="bname">{keyTitle(k.name)}</span>
							<span class="bdesc">{action(k)}</span>
							{#if gel}<span class="gel" style:background="var(--color-gel-{gel})" title={GEL_NAMES[gel]}></span>{/if}
						</button>
					{/each}
				</div>
				</div>
			{/if}
		</div>

		<section class="changes" aria-labelledby="changes-title">
			<h2 id="changes-title" class="section-title">
				{layer === 'hypershift' ? (isMouse ? 'What Hypershift changes' : 'What Fn changes') : isMouse ? 'Buttons doing something special' : 'Keys doing something special'}
				<span class="count">{changes.length} {changes.length === 1 ? unit[0] : unit[1]}{board ? ' · Win and Fn can’t be changed' : ''}</span>
			</h2>
			{#if changes.length}
				<div class="rows">
					{#each changes as k (k.key)}
						{@const gel = gelOf(k)!}
						<button type="button" class="row" aria-pressed={k.key === selectedId} onclick={() => (selectedId = k.key)}>
							<span class="mk">{keyName(k)}</span>
							<span class="what">{action(k)}</span>
							<span class="kind"><span class="gel" style:background="var(--color-gel-{gel})"></span>{GEL_NAMES[gel]}</span>
						</button>
					{/each}
				</div>
			{:else}
				<p class="empty">{isMouse ? 'Every button does its usual job on this layer.' : 'Every key sends its own key on this layer.'}</p>
			{/if}
		</section>

		{#snippet panel()}
			{#if selected}
				{#key `${selected.key}-${layer}`}
					<div class="insp" in:fade={{ duration: ms(140) }}>
						<h2 class="kname">{layer === 'hypershift' ? (isMouse ? 'Hypershift + ' : 'Fn + ') : ''}{keyName(selected)}</h2>
						<p class="now"><span class="label">Does now</span>{action(selected)}</p>

						<CheckNotice {deviceId} {caps} features={['keymap']} {onchecks} compact />

						<fieldset class="edit" disabled={isLocked || loading || busy}>
						{#if !capturing}
							<button bind:this={captureBtnEl} type="button" class="btn-quiet capture-btn" onclick={startCapture}>
								<KeyboardIcon size={14} />Press a shortcut
							</button>
						{:else}
							<div bind:this={captureBoxEl} class="capture-box" role="status" aria-live="polite" tabindex="-1">
								<div class="capture-head">
									<span class="capture-prompt">
										{#if heldModPrompt}Holding {heldModPrompt} + … · Esc to cancel{:else}Press any key or shortcut now · Esc to cancel{/if}
									</span>
									<button type="button" class="btn-quiet capture-cancel" onclick={() => stopCapture(true)}>Cancel</button>
								</div>
								<p class="note">Captured locally in this window only — not saved until you confirm below.</p>
								{#if captureError}<p class="capture-err">{captureError}</p>{/if}
							</div>
						{/if}
						<div class="search">
							<Search size={14} />
							<input
								bind:this={searchEl}
								class="input"
								type="search"
								role="combobox"
								aria-autocomplete="list"
								aria-expanded={flatOptions.length > 0}
								aria-controls="{pickerId}-list"
								aria-activedescendant={activeIndex >= 0 && flatOptions[activeIndex] ? `${pickerId}-opt-${activeIndex}` : undefined}
								placeholder="Search keys and actions"
								aria-label="Search keys and actions"
								autocomplete="off"
								bind:value={query}
								onkeydown={onSearchKeydown}
							/>
						</div>
						<div id="{pickerId}-list" class="options" role="listbox" aria-label="Change to">
							{#each filtered as [group, opts] (group)}
								<p class="group">{group}</p>
								{#each opts as o (o.spec)}
									{@const idx = flatIndexBySpec.get(o.spec) ?? -1}
									<button
										id="{pickerId}-opt-{idx}"
										bind:this={optionEls[idx]}
										type="button"
										role="option"
										tabindex={-1}
										class={{ active: idx === activeIndex }}
										aria-selected={o.spec === draftBase}
										onfocus={() => (activeIndex = idx)}
										onmouseenter={() => (activeIndex = idx)}
										onkeydown={(e) => onOptionKeydown(e, idx)}
										onclick={() => choose(o.spec)}
									>
										{o.label}{#if o.spec === selected.function}<span class="cur">current</span>{/if}
									</button>
								{/each}
							{:else}
								<p class="empty">Nothing matches “{query}”.</p>
							{/each}
						</div>

						{#if draft.type === 'key'}
							<div class="mods-wrap">
								<p class="label">Hold together with</p>
								<div class="mods" role="group" aria-label="Hold together with">
									{#each MODIFIERS as m (m.spec)}
										<button
											type="button"
											class="mod"
											title={m.fullLabel}
											aria-label={m.fullLabel}
											aria-pressed={draft.mods.includes(m.spec)}
											onclick={() => toggleMod(m.spec)}
										>{m.label}</button>
									{/each}
								</div>
							</div>
						{:else if draft.type === 'macro'}
							{@const m = draft}
							<div class="mods-wrap">
								<p class="label">Play it</p>
								<Segmented label="Play it" options={MACRO_MODES.map((o) => ({ ...o, value: String(o.value) }))} value={String(m.mode)} onchange={(mode) => (draft = { ...m, mode: Number(mode) })} />
							</div>
						{:else if draft.type === 'other'}
							<p class="note">This key uses a kind of action uncoil can't edit yet (DPI, profile or a Synapse-only key). Pick something above to replace it.</p>
						{/if}
						</fieldset>

						{#if dirty}
							<p class="now" in:fade={{ duration: ms(140) }}><span class="label">Will do</span>{action({ function: draftSpec, description: describeFunction(draftSpec, deviceId) })}</p>
						{/if}

						<div class="actions">
							<WriteButton
								label="Save to {word}"
								warning="This is saved in the {word}'s own memory, so it works even without uncoil. Restore original puts back what was there before."
								disabled={!dirty || isLocked}
								{busy}
								onconfirm={() => write('keymap.set')}
							/>
							<WriteButton quiet label="Restore original" warning="Puts back what this {unit[0]} did before uncoil changed it (or the factory setting)." disabled={isLocked} {busy} onconfirm={() => write('keymap.reset')} />
						</div>
						{#if outcome}
							<p class="outcome" class:bad={!outcome.ok} role="status" in:fade={{ duration: ms(160) }}>{outcome.text}</p>
						{/if}
					</div>
				{/key}
			{:else}
				<p class="note">Pick a {unit[0]} to change it.</p>
			{/if}
		{/snippet}
	</Workspace>
{/if}

<style>
	.loading {
		margin: 24px 28px;
		color: var(--color-ink-3);
	}
	.layer {
		width: 250px;
	}
	.map {
		container: map / inline-size;
		display: grid;
		justify-items: center;
		transition: opacity var(--t-mid) var(--ease);
	}
	.map[aria-busy='true'] {
		opacity: 0.6;
	}
	.map :global(.board) {
		max-width: 900px;
	}
	.mouse-stage {
		display: grid;
		grid-template-columns: minmax(280px, 420px) minmax(0, 1fr);
		gap: 28px;
		align-items: center;
		width: 100%;
	}
	.buttons {
		display: grid;
		gap: 6px;
		width: 100%;
	}
	.buttons button {
		display: grid;
		grid-template-columns: 140px 1fr auto;
		align-items: center;
		gap: 12px;
		height: 40px;
		padding: 0 12px;
		border: var(--hair);
		border-radius: var(--radius);
		background: var(--color-surface);
		text-align: left;
	}
	.buttons button:hover {
		border-color: var(--color-seam-2);
	}
	.buttons button[aria-selected='true'] {
		border-color: var(--color-select);
		box-shadow: inset 0 0 0 1px var(--color-select);
	}
	.keylist-wrap {
		display: grid;
		gap: 10px;
		width: 100%;
	}
	.keylist {
		grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
		max-height: 440px;
		overflow-y: auto;
	}
	.bname {
		font-weight: 600;
	}
	.bdesc {
		color: var(--color-ink-3);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.changes {
		display: grid;
		gap: 10px;
		container-type: inline-size;
	}
	@container (max-width: 600px) {
		.changes .rows {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	.count {
		margin-left: 6px;
		color: var(--color-ink-3);
		font-family: var(--font-sans);
		font-size: 12px;
		font-weight: 400;
	}
	.rows {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 6px 16px;
	}
	.row {
		display: grid;
		grid-template-columns: 52px minmax(0, 1fr) auto;
		align-items: center;
		gap: 12px;
		height: 38px;
		padding: 0 10px 0 6px;
		border: 1px solid transparent;
		border-radius: var(--radius);
		background: var(--color-surface);
		text-align: left;
	}
	.row:hover {
		border-color: var(--color-seam-2);
	}
	.row[aria-pressed='true'] {
		border-color: var(--color-select);
	}
	.mk {
		display: grid;
		place-items: center;
		height: 26px;
		border-radius: var(--radius-sm);
		background: var(--cap);
		box-shadow: inset 0 -2px 0 var(--cap-edge), 0 0 0 1px var(--cap-edge);
		font-size: 11.5px;
		font-weight: 600;
	}
	.what {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.kind {
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--color-ink-3);
		font-size: 12px;
		white-space: nowrap;
	}
	.empty,
	.note {
		margin: 0;
		color: var(--color-ink-3);
		font-size: 12px;
		line-height: 1.5;
	}
	.insp,
	.edit {
		display: grid;
		gap: 14px;
	}
	.edit {
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
		transition: opacity var(--t-mid) var(--ease);
	}
	.edit:disabled {
		opacity: 0.45;
	}
	.kname {
		margin: 0;
		font-family: var(--font-display);
		font-size: 22px;
		font-weight: 600;
	}
	.now {
		display: grid;
		gap: 2px;
		margin: 0;
		font-size: 14px;
		font-weight: 600;
	}
	.now .label {
		font-weight: 500;
	}
	.capture-btn {
		justify-self: start;
	}
	.capture-box {
		display: grid;
		gap: 8px;
		padding: 10px 12px;
		border: 1.5px solid var(--color-select);
		border-radius: var(--radius);
		background: var(--color-surface);
	}
	.capture-box:focus-visible {
		outline: 2px solid var(--color-select);
		outline-offset: 2px;
	}
	.capture-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
	}
	.capture-prompt {
		color: var(--color-ink);
		font-size: 12.5px;
		font-weight: 600;
		line-height: 1.4;
	}
	.capture-cancel {
		height: 28px;
		padding: 0 10px;
		font-size: 12px;
	}
	.capture-err {
		margin: 0;
		color: var(--color-warn);
		font-size: 12px;
		line-height: 1.4;
	}
	.search {
		position: relative;
		display: grid;
		align-items: center;
		color: var(--color-ink-3);
	}
	.search :global(svg) {
		position: absolute;
		left: 10px;
		pointer-events: none;
	}
	.search input {
		width: 100%;
		padding-left: 30px;
	}
	.options {
		display: grid;
		max-height: 240px;
		overflow: auto;
		padding: 4px;
		border: var(--hair);
		border-radius: var(--radius);
		background: var(--color-surface);
	}
	.group {
		margin: 8px 8px 3px;
		color: var(--color-ink-3);
		font-size: 11.5px;
		font-weight: 500;
	}
	.group:first-child {
		margin-top: 4px;
	}
	.options button {
		display: flex;
		align-items: center;
		justify-content: space-between;
		height: 30px;
		padding: 0 8px;
		border: 1px solid transparent;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--color-ink-2);
		text-align: left;
	}
	.options button:hover,
	.options button.active {
		background: var(--color-surface-2);
		color: var(--color-ink);
	}
	.options button.active {
		border-color: var(--color-seam-2);
	}
	.options button:active {
		background: var(--color-surface-3);
		border-color: var(--color-ink-3);
	}
	.options button[aria-selected='true'] {
		background: var(--color-surface-2);
		border-color: var(--color-select);
		color: var(--color-ink);
		font-weight: 600;
	}
	.options button:focus-visible {
		outline: 2px solid var(--color-select);
		outline-offset: -2px;
	}
	.cur {
		color: var(--color-ink-3);
		font-size: 11px;
		font-weight: 400;
	}
	.mods-wrap {
		display: grid;
		gap: 6px;
	}
	.mods-wrap .label {
		margin: 0;
	}
	.mods {
		display: grid;
		grid-template-columns: repeat(4, 1fr);
		gap: 6px;
	}
	.mod {
		height: 30px;
		padding: 0 4px;
		border: var(--hair-strong);
		border-radius: var(--radius);
		background: none;
		color: var(--color-ink-2);
		font-size: 12px;
		font-weight: 500;
		white-space: nowrap;
		transition:
			background-color var(--t-mid) var(--ease),
			border-color var(--t-mid) var(--ease),
			color var(--t-mid) var(--ease);
	}
	.mod:hover {
		border-color: var(--color-ink-4);
		background: var(--color-surface-2);
		color: var(--color-ink);
	}
	.mod:active {
		border-color: var(--color-ink-3);
		background: var(--color-surface-3);
	}
	.mod[aria-pressed='true'] {
		border-color: var(--color-ink);
		background: var(--color-ink);
		color: var(--color-ground);
	}
	.mod:focus-visible {
		outline: 2px solid var(--color-select);
		outline-offset: 2px;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.actions :global(.write:has(.confirm)) {
		flex-basis: 100%;
	}
	@container map (max-width: 600px) {
		.mouse-stage {
			grid-template-columns: minmax(0, 1fr);
			justify-items: center;
		}
		.buttons {
			max-width: 520px;
		}
	}
</style>
