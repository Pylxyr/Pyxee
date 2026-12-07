import '@fontsource-variable/google-sans-flex/wdth.css';
import './app.css';
import { viewFromSearch } from './lib/windows';
import { restoreSettings } from './lib/persist';
import { guardNativeMenu } from './lib/nativemenu';

// One bundle, three windows: the main app, the tray flyout and the mini player.
const view = viewFromSearch(location.search);
// No Back / Refresh / Print menu on a right-click that has no menu of Pyxee's own (lib/nativemenu.ts), in every window.
guardNativeMenu();

// The page's settings are kept in the data folder as well as in the web view (see lib/persist.ts). Anything the web view
// lost is put back before the app is loaded, because the stores read their settings when their module is first imported;
// that is why the app is imported only after this. Outside the app window this returns at once.
async function start() {
  await restoreSettings({ mirror: view === 'main' });
  const [{ mount }, { default: App }, { default: Flyout }, { default: Mini }] = await Promise.all([
    import('svelte'),
    import('./App.svelte'),
    import('./views/Flyout.svelte'),
    import('./views/Mini.svelte'),
  ]);
  const Root = view === 'flyout' ? Flyout : view === 'mini' ? Mini : App;
  mount(Root, { target: document.getElementById('app')! });
}

void start();
