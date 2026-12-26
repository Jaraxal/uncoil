<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import Workspace from '#lib/components/Workspace.svelte';
	import { pageTitle } from '#lib/pages.ts';
	import OptionList from '#lib/components/OptionList.svelte';
	import Slider from '#lib/components/Slider.svelte';
	import WriteButton from '#lib/components/WriteButton.svelte';
	import PipeUnavailable from '#lib/components/PipeUnavailable.svelte';
	import CheckNotice from '#lib/components/CheckNotice.svelte';
	import { daemon } from '#lib/api.ts';
	import { pipe, loadDevices, errorText } from '#lib/daemon.svelte.ts';
	import { locked } from '#lib/checks.ts';
	import { DIAL_MODES } from '#lib/keys.ts';
	import type { Capabilities, DialState, Feature, FeatureCheck, OledState, ProfileInfo, WriteResult } from '#lib/types.ts';

	let { deviceId }: { deviceId: string } = $props();
	type Note = { ok: boolean; text: string } | null;

	onMount(() => {
		if (!pipe.loaded) loadDevices();
	});
	const device = $derived(pipe.devices.find((d) => d.id === deviceId) ?? null);
	const present = $derived(!!device);

	// Experimental devices (and unconfirmed features): saving stays off until the read-only check passes.
	let caps = $state<Capabilities | null>(null);
	const features = $derived(device?.features ?? caps?.features ?? []);
	const hasDial = $derived(features.includes('dial'));
	const hasOled = $derived(features.includes('oled'));
	let profiles = $state<ProfileInfo | null>(null);
	let selectedProfile = $state<number | null>(null);
	let profileNeeded = $state(false);
	let loadedProfile = $state<number | null>(null);
	let hasLoaded = $state(false);
	let dial = $state<DialState | null>(null);
	let dialChoice = $state<string | null>(null);
	let dialLoading = $state(false);
	let dialError = $state<string | null>(null);
	let dialBusy = $state(false);
	let dialNote = $state<Note>(null);
	let oled = $state<OledState | null>(null);
	let oledBright = $state(100);
	let oledBusy = $state(false);
	let oledNote = $state<Note>(null);
	let openConfirm = $state<'dial' | 'oled' | null>(null);
	let loadToken = 0;
	let dialToken = 0;

	const dialModeLabel = (m: string | null | undefined) => (m ? (DIAL_MODES[m] ?? m) : 'Unknown');
	const dialLocked = $derived(locked(caps, 'dial'));
	const oledLocked = $derived(locked(caps, 'oled'));
	const gated = $derived((['dial', 'oled'] as Feature[]).filter((f) => features.includes(f)));
	const onchecks = (checks: FeatureCheck[]) => caps && (caps = { ...caps, checks });
	const dialModes = $derived(caps?.dial_modes ?? []);

	async function loadDial(id: string, profile: number) {
		const token = ++dialToken;
		dialLoading = true;
		dialError = null;
		dialNote = null;
		openConfirm = null;
		dial = null;
		dialChoice = null;
		loadedProfile = null;
		try {
			const s = await daemon<DialState>('dial.get', id, { profile });
			if (token !== dialToken || id !== deviceId) return;
			dial = s;
			dialChoice = s.mode;
			loadedProfile = profile;
			hasLoaded = true;
		} catch (e) {
			if (token !== dialToken || id !== deviceId) return;
			dialError = errorText(e);
			dialNote = { ok: false, text: dialError };
		} finally {
			if (token === dialToken) dialLoading = false;
		}
	}

	async function initDevice(id: string, wantDial: boolean, wantOled: boolean) {
		const token = ++loadToken;
		dialToken++;
		caps = null;
		profiles = null;
		selectedProfile = null;
		loadedProfile = null;
		hasLoaded = false;
		profileNeeded = false;
		dial = null;
		dialChoice = null;
		dialLoading = false;
		dialError = null;
		dialNote = null;
		oled = null;
		oledNote = null;
		openConfirm = null;

		try {
			const [c, o] = await Promise.all([
				daemon<Capabilities>('capabilities', id),
				wantOled
					? daemon<OledState>('oled.get', id).catch((e) => {
							if (token === loadToken) oledNote = { ok: false, text: errorText(e) };
							return null;
						})
					: Promise.resolve(null)
			]);
			if (token !== loadToken) return;
			caps = c;
			if (o) {
				oled = o;
				oledBright = o.brightness ?? 100;
				hasLoaded = true;
			}
			if (!wantDial) return;

			let p: number;
			if (c.features.includes('profiles')) {
				const pInfo = await daemon<ProfileInfo>('profile.list', id);
				if (token !== loadToken) return;
				profiles = pInfo;
				if (pInfo.active !== null && pInfo.ids.includes(pInfo.active)) {
					p = pInfo.active;
				} else if (pInfo.ids.length === 1) {
					p = pInfo.ids[0];
				} else if (pInfo.ids.length > 1) {
					profileNeeded = true;
					return;
				} else {
					dialNote = { ok: false, text: 'The keyboard did not report any onboard profiles.' };
					return;
				}
			} else {
				p = 1;
			}
			selectedProfile = p;
			if (token !== loadToken) return;
			await loadDial(id, p);
		} catch (e) {
			if (token !== loadToken) return;
			const note = { ok: false, text: errorText(e) };
			if (wantDial) dialNote = note;
			if (wantOled) oledNote = note;
		}
	}

	$effect(() => {
		const id = deviceId;
		const d = hasDial;
		const o = hasOled;
		if (present) untrack(() => initDevice(id, d, o));
	});

	function switchProfile(p: number) {
		if (!Number.isFinite(p) || dialBusy || (p === selectedProfile && !dialError)) return;
		selectedProfile = p;
		profileNeeded = false;
		loadDial(deviceId, p);
	}

	const dialReady = $derived(!!dial && selectedProfile !== null && loadedProfile === selectedProfile && !dialLoading && !dialError);

	async function saveDial() {
		if (!dialChoice || selectedProfile === null) return;
		const id = deviceId;
		const profile = selectedProfile;
		const requested = dialChoice;
		dialBusy = true;
		dialNote = null;
		try {
			const r = await daemon<WriteResult<DialState>>('dial.set', id, { mode: requested, profile, write: true });
			if (id !== deviceId || profile !== selectedProfile) return;
			dial = r.after;
			if (r.verified) dialChoice = r.after.mode;
			dialNote = r.unchanged
				? { ok: true, text: 'It was already in that mode.' }
				: r.verified
					? { ok: true, text: `Saved on Profile ${profile}. The keyboard reads back ${dialModeLabel(r.after.mode)}.` }
					: { ok: false, text: `Requested ${dialModeLabel(requested)} on Profile ${profile}, but the keyboard reads back ${dialModeLabel(r.after.mode)}.` };
		} catch (e) {
			if (id !== deviceId || profile !== selectedProfile) return;
			dialNote = { ok: false, text: errorText(e) };
		} finally {
			dialBusy = false;
		}
	}

	async function saveOled() {
		const id = deviceId;
		const requested = Math.round(oledBright);
		oledBusy = true;
		oledNote = null;
		try {
			const r = await daemon<WriteResult<number>>('oled.set', id, { brightness: requested, write: true });
			if (id !== deviceId) return;
			if (oled) oled.brightness = r.after;
			oledNote = r.unchanged
				? { ok: true, text: 'It was already at that brightness.' }
				: r.verified
					? { ok: true, text: `Saved. The screen reads back ${r.after}%.` }
					: { ok: false, text: `Requested ${requested}%, but the screen reads back ${r.after}%.` };
		} catch (e) {
			if (id !== deviceId) return;
			oledNote = { ok: false, text: errorText(e) };
		} finally {
			oledBusy = false;
		}
	}

	const dialWarning = $derived(
		dial?.mode
			? `Saves the dial mode on Profile ${selectedProfile ?? '?'} in the keyboard's memory. Choose ${dialModeLabel(dial.mode)} and save again to undo.`
			: `Saves the dial mode on Profile ${selectedProfile ?? '?'} in the keyboard's memory. Pick another mode and save again to change it back.`
	);
	const dialSummary = $derived(
		selectedProfile !== null && dialChoice
			? `Profile ${selectedProfile} · Dial mode · ${dialModeLabel(dial?.mode)} → ${dialModeLabel(dialChoice)}`
			: undefined
	);
	const oledSummary = $derived(
		oled ? `Screen brightness · ${oled.brightness ?? '?'}% → ${Math.round(oledBright)}%` : undefined
	);
	const lower = (s: string | null) => (s ? s.toLowerCase().replace(/_/g, ' ').replace(/^\w/, (c) => c.toUpperCase()) : '—');
</script>

{#if !pipe.loaded}
	<p class="loading">Connecting to the engine…</p>
{:else if pipe.unreachable || (!device && !hasLoaded)}
	<PipeUnavailable page="dial" unreachable={pipe.unreachable} />
{:else}
	<Workspace title={pageTitle('dial')} scope="device" subtitle="Saved in the keyboard, so they work without uncoil.">
		{#snippet tools()}
			{#if hasDial && profiles && profiles.ids.length > 1}
				<label class="prof">
					<span class="sr-only">Onboard profile</span>
					<select
						class="input"
						value={selectedProfile === null ? '' : String(selectedProfile)}
						disabled={dialBusy || dialLoading}
						onchange={(e) => switchProfile(Number(e.currentTarget.value))}
					>
						{#if selectedProfile === null}
							<option value="" disabled>Choose profile…</option>
						{/if}
						{#each profiles.ids as p (p)}
							<option value={String(p)}>Profile {p}{profiles.active === p ? ' (active)' : ''}</option>
						{/each}
					</select>
				</label>
			{:else if hasDial && profiles && profiles.ids.length === 1}
				<span class="prof-tag">Profile {profiles.ids[0]}{profiles.active === profiles.ids[0] ? ' (active)' : ''}</span>
			{/if}
		{/snippet}

		<CheckNotice {deviceId} {caps} features={gated} {onchecks} />
		<div class="grid">
			{#if hasDial}
				<section class="card" aria-labelledby="dial-title">
					<h2 id="dial-title" class="section-title">Dial</h2>
					{#if profileNeeded}
						<p class="note">The keyboard didn’t report which profile is active. Pick a profile above to view and edit the dial.</p>
					{:else}
						<p class="note">
							What turning the dial does.{#if selectedProfile !== null} Editing Profile {selectedProfile}{profiles?.active === selectedProfile ? ' (active)' : profiles?.active != null ? ` (Profile ${profiles.active} is active)` : ''}.{/if}
						</p>
						<fieldset class="card-edit" disabled={dialLocked || !dialReady || dialBusy}>
							<OptionList
								label="Dial mode"
								options={dialModes.map((m) => ({ value: m, label: DIAL_MODES[m] ?? m, note: m === 'VOLUME' ? 'Tested' : undefined }))}
								value={dialChoice}
								current={dial?.mode ?? null}
								onchange={(v) => (dialChoice = v)}
							/>
						</fieldset>
						<p class="note">Volume is tested. The others are sent exactly as Synapse sends them; whether the keyboard acts on them without Synapse hasn't been checked yet.</p>
						<WriteButton
							label="Save to keyboard"
							summary={dialSummary}
							warning={dialWarning}
							snapshotKey="{deviceId}|dial|p{selectedProfile ?? ''}|{dial?.mode ?? ''}|{dialChoice ?? ''}"
							isOpen={openConfirm === 'dial'}
							onopenchange={(open) => (openConfirm = open ? 'dial' : openConfirm === 'dial' ? null : openConfirm)}
							disabled={!dialChoice || !dialReady || dialChoice === dial?.mode || dialLocked}
							busy={dialBusy}
							onconfirm={saveDial}
						/>
					{/if}
					{#if dialNote}
						<p class="outcome" class:bad={!dialNote.ok} role="status">{dialNote.text}</p>
						{#if dialError}
							<button type="button" class="btn-quiet" disabled={dialLoading || dialBusy} onclick={() => (selectedProfile !== null ? loadDial(deviceId, selectedProfile) : initDevice(deviceId, hasDial, hasOled))}>Retry</button>
						{/if}
					{/if}
				</section>
			{/if}
			{#if hasOled}
				<section class="card" aria-labelledby="oled-title">
					<h2 id="oled-title" class="section-title">Screen</h2>
					<p class="note">The keyboard's small display.</p>
					<Slider label="Brightness" min={0} max={100} bind:value={oledBright} format={(v) => `${Math.round(v)}%`} disabled={oledLocked || oledBusy || !oled} />
					<WriteButton
						label="Save brightness"
						summary={oledSummary}
						warning="Saves the screen brightness in the keyboard's memory. It was {oled?.brightness ?? '?'}% before."
						snapshotKey="{deviceId}|oled|{oled?.brightness ?? ''}|{Math.round(oledBright)}"
						isOpen={openConfirm === 'oled'}
						onopenchange={(open) => (openConfirm = open ? 'oled' : openConfirm === 'oled' ? null : openConfirm)}
						disabled={!oled || Math.round(oledBright) === oled.brightness || oledLocked}
						busy={oledBusy}
						onconfirm={saveOled}
					/>
					{#if oledNote}<p class="outcome" class:bad={!oledNote.ok} role="status">{oledNote.text}</p>{/if}
					{#if oled}
						<dl class="readout">
							<div><dt>Dims after</dt><dd class="num">{oled.time_to_dim_minutes ?? '—'} min</dd></div>
							<div><dt>Home screen</dt><dd>{lower(oled.home_screen)}</dd></div>
							<div><dt>Shows</dt><dd>{lower(oled.active_item)}</dd></div>
							<div><dt>Low power mode</dt><dd>{oled.low_power_mode == null ? '—' : oled.low_power_mode ? 'On' : 'Off'}</dd></div>
						</dl>
						<p class="note">Only brightness can be changed so far; the rest is read from the keyboard.</p>
					{/if}
				</section>
			{/if}
			{#if !hasDial && !hasOled}
				<p class="note">This device has no dial or screen.</p>
			{/if}
		</div>
	</Workspace>
{/if}

<style>
	.loading {
		margin: 24px 28px;
		color: var(--color-ink-3);
	}
	.prof select {
		height: 32px;
		padding: 0 10px;
	}
	.prof-tag {
		color: var(--color-ink-3);
		font-size: 12px;
		white-space: nowrap;
	}
	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		padding: 0;
		margin: -1px;
		overflow: hidden;
		clip: rect(0, 0, 0, 0);
		white-space: nowrap;
		border: 0;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 16px;
		align-items: start;
		max-width: 980px;
	}
	.card {
		display: grid;
		gap: 12px;
		padding: 18px;
		border: var(--hair);
		border-radius: var(--radius-lg);
		background: var(--color-surface);
	}
	.card-edit {
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
		transition: opacity var(--t-mid) var(--ease);
	}
	.card-edit:disabled {
		opacity: 0.45;
	}
	.card :global(.write:has(.confirm)) {
		width: 100%;
	}
	.note {
		margin: 0;
		color: var(--color-ink-3);
		font-size: 12px;
		line-height: 1.5;
	}
	.readout {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 12px 18px;
		margin: 4px 0 0;
		padding-top: 14px;
		border-top: var(--hair);
	}
	.readout div {
		display: grid;
		gap: 2px;
	}
	dt {
		color: var(--color-ink-3);
		font-size: 12px;
	}
	dd {
		margin: 0;
		font-weight: 500;
	}
	@container view (max-width: 640px) {
		.grid {
			grid-template-columns: minmax(0, 1fr);
		}
	}
</style>
