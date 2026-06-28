import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const css = readFileSync(resolve(root, 'src/app.css'), 'utf8');
const tauriConfig = JSON.parse(readFileSync(resolve(root, 'src-tauri/tauri.conf.json'), 'utf8'));
const proxyPanel = readFileSync(resolve(root, 'src/lib/components/proxy/ProxyPanel.svelte'), 'utf8');
const sessionItem = readFileSync(resolve(root, 'src/lib/components/proxy/SessionItem.svelte'), 'utf8');
const contentTabs = readFileSync(resolve(root, 'src/lib/components/proxy/ContentTabs.svelte'), 'utf8');
const requestTab = readFileSync(resolve(root, 'src/lib/components/proxy/tabs/RequestTab.svelte'), 'utf8');
const responseTab = readFileSync(resolve(root, 'src/lib/components/proxy/tabs/ResponseTab.svelte'), 'utf8');
const bodyViewer = readFileSync(resolve(root, 'src/lib/components/proxy/detail/BodyViewer.svelte'), 'utf8');
const pcapPanel = readFileSync(resolve(root, 'src/lib/components/pcap/PcapPanel.svelte'), 'utf8');
const settingsPage = readFileSync(resolve(root, 'src/lib/components/SettingsPage.svelte'), 'utf8');

const failures = [];

function requireMatch(name, source, pattern) {
  if (!pattern.test(source)) failures.push(name);
}

function rejectMatch(name, source, pattern) {
  if (pattern.test(source)) failures.push(name);
}

requireMatch('title bar height token is 38px', css, /--titlebar-height:\s*38px/);
const mainWindow = tauriConfig.app.windows.find((window) => (window.label ?? 'main') === 'main');
if (mainWindow?.trafficLightPosition?.y !== 24) {
  failures.push('macOS traffic lights are vertically centered in the 38px title bar');
}
requireMatch('toolbar height token is 40px', css, /--toolbar-height:\s*40px/);
requireMatch('status bar height token is 24px', css, /--statusbar-height:\s*24px/);
requireMatch('default control token is 28px', css, /--control-default:\s*28px/);
requireMatch('compact control token is 24px', css, /--control-compact:\s*24px/);

requireMatch('Proxy has a 719px single-pane breakpoint', css, /@media\s*\(max-width:\s*719px\)/);
requireMatch('Proxy narrow mode hides the inactive sidebar', css, /\.workspace\.detail-open\s+\.sidebar\s*{[^}]*display:\s*none/s);
requireMatch('Proxy splitter uses an 8px grid track', css, /grid-template-columns:\s*auto\s+8px\s+minmax\(0,\s*1fr\)/);
requireMatch('Proxy persists the sidebar width', proxyPanel, /qianlier-sidebar-width/);
requireMatch('session rows use compact target and status content', sessionItem, /record-target[\s\S]*status/);
requireMatch('session rows use a flexible single-line layout', css, /\.record-row\s*{[^}]*display:\s*flex/s);
requireMatch('session rows use compact single-line geometry', css, /\.record-row\s*{[^}]*height:\s*38px/s);
requireMatch('content navigation has five stable views', contentTabs, /\['Overview', 'Request', 'Response', 'Timing', 'Notes'\]/);
rejectMatch('content navigation removes duplicated legacy inspectors', contentTabs, /HeadersTab|CookiesTab|SslTab/);
requireMatch('Request groups headers and body under the request', requestTab, /HeaderList[\s\S]*BodyViewer/);
requireMatch('Response groups headers and body under the response', responseTab, /HeaderList[\s\S]*BodyViewer/);
requireMatch('Request uses General Headers Body bookmarks', requestTab, /general[^\n]*General[\s\S]*headers[^\n]*Headers[\s\S]*body[^\n]*Body/);
requireMatch('Response uses General Headers Body bookmarks', responseTab, /general[^\n]*General[\s\S]*headers[^\n]*Headers[\s\S]*body[^\n]*Body/);
requireMatch('bookmark navigation exposes section metadata', `${requestTab}\n${responseTab}`, /Object\.keys\(headers\)\.length[\s\S]*body\?\.size/);
rejectMatch('bookmark active state avoids decorative gradients', css, /\.bm-item\.active\s*{[^}]*gradient/s);
requireMatch('bookmark navigation becomes horizontal in narrow mode', css, /@media\s*\(max-width:\s*719px\)[\s\S]*\.bm-nav\s*{[^}]*flex-direction:\s*row/s);
rejectMatch('body viewer must expose full captured content', `${bodyViewer}\n${css}`, /\.body-content\s*{[^}]*max-height:/s);

requireMatch('PCAP workspace grows inside its panel', css, /\.pcap-workspace\s*{[^}]*flex:\s*1/s);
requireMatch('PCAP workspace reserves an adjustable detail row', css, /grid-template-rows:\s*minmax\(0,\s*1fr\)\s+8px\s+var\(--detail-height/);
requireMatch('PCAP exposes both resize handles', pcapPanel, /pane-resize-row[\s\S]*pane-resize-column/);

requireMatch('Settings has a compact navigation control', settingsPage, /settings-section-select/);
requireMatch('Settings switches to one column at 640px', css, /@media\s*\(max-width:\s*640px\)[\s\S]*\.settings-body\s*{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)/);

rejectMatch('detail components must not use viewport-derived 220px heights', `${css}\n${settingsPage}`, /calc\(100vh\s*-\s*220px\)/);

if (failures.length > 0) {
  console.error('UI layout contract failed:');
  for (const failure of failures) console.error(`- ${failure}`);
  process.exitCode = 1;
} else {
  console.log('UI layout contract passed (29 checks).');
}
