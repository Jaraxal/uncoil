/** Extract the lowercase git commit hash from a build string (`"<sha>, <date>"` or `"<sha>"`), ignoring any build date. */
export function buildCommit(build?: string | null): string {
	const head = (build ?? '').split(',')[0].trim();
	return /^[0-9a-f]{1,40}$/i.test(head) ? head.toLowerCase() : '';
}

/** Compare two `(version, build)` pairs by version and commit only (ignoring UTC build dates). */
export function buildMatches(
	aVersion: string,
	aBuild: string | null | undefined,
	bVersion: string,
	bBuild: string | null | undefined
): boolean {
	return aVersion === bVersion && buildCommit(aBuild) === buildCommit(bBuild);
}
