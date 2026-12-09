import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';

/**
 * The whole stylesheet as the build sees it, for tests: `src/app.css` with each `@import './…'` of ours replaced by
 * that file, in place (so the cascade order is the real one). Package imports (`tailwindcss`) are left as they are.
 * Line endings come back as LF, whatever the checkout has.
 */
export function readStylesheet(file = resolve(process.cwd(), 'src/app.css')): string {
  const text = readFileSync(file, 'utf8').replace(/\r\n/g, '\n');
  return text.replace(/^@import '(\.{1,2}\/[^']+)';$/gm, (_, rel: string) => readStylesheet(resolve(dirname(file), rel)).replace(/\n$/, ''));
}

/** The files `app.css` imports, in order (paths relative to `src`). */
export function stylesheetParts(): string[] {
  const text = readFileSync(resolve(process.cwd(), 'src/app.css'), 'utf8');
  return [...text.matchAll(/^@import '\.\/([^']+)';$/gm)].map((m) => m[1]!);
}
