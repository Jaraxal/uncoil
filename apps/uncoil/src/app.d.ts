// See https://svelte.dev/docs/kit/types#app.d.ts
declare global {
	namespace App {}
	/** The app's version, from package.json (vite.config.ts). */
	const __APP_VERSION__: string;
	/** The app's build metadata (short commit hash and UTC build date), from vite.config.ts. */
	const __APP_BUILD__: string;
}

export {};
