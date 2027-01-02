import { execFileSync } from 'node:child_process';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';
import pkg from './package.json' with { type: 'json' };

function sanitizeCommit(raw: string): string {
	const s = raw.trim();
	return /^[0-9a-fA-F]{1,12}$/.test(s) ? s.toLowerCase() : '';
}

function resolveBuild(): string {
	const envCommit = process.env.UNCOIL_BUILD_COMMIT?.trim();
	let commit = envCommit ? sanitizeCommit(envCommit) : '';
	if (!commit) {
		try {
			commit = sanitizeCommit(execFileSync('git', ['rev-parse', '--short=7', 'HEAD'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }));
		} catch {
			commit = '';
		}
	}
	const envDate = process.env.UNCOIL_BUILD_DATE?.trim();
	let date = envDate ?? '';
	if (!date) {
		const epoch = process.env.SOURCE_DATE_EPOCH?.trim();
		const ms = epoch && /^\d+$/.test(epoch) ? Number(epoch) * 1000 : Date.now();
		date = new Date(ms).toISOString().slice(0, 10);
	}
	if (commit && date) return `${commit}, ${date}`;
	return commit || date;
}

const appBuild = resolveBuild();

// Tauri expects a fixed port and loads the static build from ../build (see src-tauri/tauri.conf.json).
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
	plugins: [
		tailwindcss(),
		sveltekit({
			// SPA: every route falls back to index.html, which Tauri serves.
			adapter: adapter({ fallback: 'index.html' })
		})
	],
	define: { __APP_VERSION__: JSON.stringify(pkg.version), __APP_BUILD__: JSON.stringify(appBuild) },
	clearScreen: false,
	server: {
		port: 1420,
		strictPort: true,
		host: host || false,
		hmr: host ? { protocol: 'ws', host, port: 1421 } : undefined,
		watch: { ignored: ['**/src-tauri/**'] }
	}
});
