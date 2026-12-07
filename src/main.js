import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import './styles.css';
import './redesign.css';
import './blackout.css';

const $ = (selector, root = document) => root.querySelector(selector);
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
const isTauri = Boolean(window.__TAURI_INTERNALS__);
const defaultState = {
  profiles: [{ id: 'default', name: 'Default', version: 'latest-release', loader: 'Vanilla' }],
  activeProfileId: 'default',
  settings: {
    accentColor: '#e8e8e8',
    language: 'de',
    motionBlurEnabled: false,
    motionBlurQuality: 'performance',
    motionBlurIntensity: 22,
    microsoftClientId: ''
  }
};

let state = structuredClone(defaultState);
let versions = [];
let activePage = 'home';
let installedVersions = new Set();
let installProgress = null;
let installRunning = false;
let launchRunning = false;
let minecraftAccount = null;
let loginCancelled = false;
let loginInProgress = false;
let modConversionRunning = false;
let modSourceProfileId = '';
let lastModConversionResult = null;

const pageLabels = { home: 'Spielen', profiles: 'Profile', versions: 'Versionen', mods: 'Mods', settings: 'Einstellungen' };

async function call(command, args = {}) {
  if (!isTauri) throw new Error('Diese Funktion benötigt den Shadxw Desktop-Launcher.');
  return invoke(command, args);
}

function toast(message, kind = 'info') {
  const node = document.createElement('div');
  node.className = `toast ${kind}`;
  node.innerHTML = `<span class="toast-mark">${kind === 'error' ? '!' : '✓'}</span><span>${escapeHtml(message)}</span>`;
  $('#toast-region').append(node);
  window.setTimeout(() => node.classList.add('show'), 10);
  window.setTimeout(() => { node.classList.remove('show'); window.setTimeout(() => node.remove(), 220); }, 3600);
}

function escapeHtml(value = '') {
  return String(value).replace(/[&<>"']/g, ch => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[ch]);
}

function activeProfile() {
  return state.profiles.find(p => p.id === state.activeProfileId) ?? state.profiles[0];
}

async function refreshState() {
  try {
    state = await call('get_app_state');
    $('#runtime-status').textContent = 'Desktop Core verbunden';
  } catch (error) {
    if (isTauri) toast(error.message || 'Launcher-Daten konnten nicht geladen werden.', 'error');
    $('#runtime-status').textContent = 'Vorschau-Modus';
  }
  applyAccent();
  updateBrandBadge();
}

function applyAccent() {
  document.documentElement.style.setProperty('--accent', state.settings?.accentColor || '#e8e8e8');
}

function updateBrandBadge() {
  $('#top-avatar').textContent = minecraftAccount?.username?.slice(0, 1)?.toUpperCase() || 'S';
  $('#top-avatar').title = minecraftAccount?.username || 'Shadxw';
}


function navigate(page) {
  activePage = page;
  $$('.nav-item[data-page]').forEach(button => button.classList.toggle('active', button.dataset.page === page));
  $('#page-title').textContent = pageLabels[page] || 'Übersicht';
  renderPage();
}

function renderPage() {
  const view = $('#view');
  view.innerHTML = '';
  if (activePage === 'home') view.innerHTML = homePage();
  if (activePage === 'profiles') view.innerHTML = profilesPage();
  if (activePage === 'versions') view.innerHTML = versionsPage();
  if (activePage === 'mods') view.innerHTML = modsPage();
  if (activePage === 'settings') view.innerHTML = settingsPage();
  bindPageEvents();
}

function selectedProfileVersion(profile = activeProfile()) {
  if (!profile) return null;
  if (profile.version !== 'latest-release') return profile.version;
  return versions.find(version => version.type === 'release')?.id || null;
}

function homePage() {
  const profile = activeProfile();
  const selectedVersion = selectedProfileVersion(profile);
  const isInstalled = Boolean(selectedVersion && installedVersions.has(selectedVersion));
  const installed = [...installedVersions].sort((a, b) => b.localeCompare(a, undefined, { numeric: true }));
  const versionLabel = selectedVersion || (profile?.version === 'latest-release' ? 'Neueste Release-Version' : 'Version auswählen');
  const connected = Boolean(minecraftAccount?.username);
  const launchLabel = launchRunning ? 'MINECRAFT STARTET' : (installRunning ? 'VERSION WIRD INSTALLIERT' : (!connected ? 'MICROSOFT-KONTO VERBINDEN' : (isInstalled ? 'JETZT SPIELEN' : 'INSTALLIEREN & SPIELEN')));
  const accountLabel = connected ? minecraftAccount.username : 'Kein Konto verbunden';
  const preparingLoader = launchRunning && ['modloader', 'modloader-complete'].includes(installProgress?.stage);
  return `
    <section class="launch-shell page-enter">
      <div class="launch-topline"><span>SHADXW / PLAY</span><span class="launch-engine"><i></i> ${connected ? 'ACCOUNT READY' : 'AUTH REQUIRED'}</span></div>
      <div class="launch-grid">
        <div class="launch-copy">
          <div class="launch-edition"><span class="edition-glyph">S</span><span>MINECRAFT JAVA EDITION</span><b>DIRECT START</b></div>
          <h1>Ready to<br/><em>play.</em></h1>
          <p class="launch-description">Deine Instanz. Deine Mods. Ein Klick bis ins Spiel.</p>
          <div class="launch-specs">
            <div><small>AKTIVES PROFIL</small><strong>${escapeHtml(profile?.name || 'Default')}</strong></div>
            <div><small>VERSION</small><strong>${escapeHtml(versionLabel)}</strong></div>
            <div><small>MODLOADER</small><strong>${escapeHtml(profile?.loader || 'Vanilla')}</strong></div>
          </div>
          <div class="account-connection ${connected ? 'is-connected' : 'is-disconnected'}">
            <span class="account-status-dot"></span>
            <span class="account-status-copy"><small>MINECRAFT ACCOUNT</small><strong>${escapeHtml(accountLabel)}</strong></span>
            ${connected ? '<button class="account-action" id="logout-account">ABMELDEN</button>' : '<button class="account-action" id="connect-account">VERBINDEN</button>'}
          </div>
          <div class="launch-controls">
            <button class="launch-button" id="home-play" ${(launchRunning || installRunning) ? 'disabled' : ''}>
              <span class="launch-button-icon">${launchRunning ? '<span class="mini-spinner"></span>' : '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5.8v12.4L18 12 8 5.8Z" fill="currentColor"/></svg>'}</span>
              <span><b>${launchLabel}</b><small>${!connected ? 'EINMALIG ANMELDEN, DANACH EIN-KLICK-START' : (isInstalled ? 'DIREKT IN MINECRAFT STARTEN' : 'VERSION WIRD VOR DEM START INSTALLIERT')}</small></span>
              <span class="launch-arrow">↗</span>
            </button>
            <button class="square-action" id="home-open-profiles" title="Profile verwalten">⌘</button>
          </div>
          ${(installRunning || preparingLoader) && activePage === 'home' ? `<div class="home-install-progress"><div><span>${preparingLoader ? `${escapeHtml(profile?.loader || 'MODLOADER').toUpperCase()} WIRD VORBEREITET` : 'MINECRAFT-DATEIEN WERDEN INSTALLIERT'}</span><b class="home-progress-percent">${Number(installProgress?.percent || 0)}%</b></div><div class="home-progress-track"><i class="home-install-progress-bar" style="width:${Number(installProgress?.percent || 0)}%"></i></div><small class="home-progress-message">${escapeHtml(installProgress?.currentFile || installProgress?.message || 'Installer wird vorbereitet …')}</small></div>` : ''}
          <div class="launch-footnote"><span class="footnote-mark">i</span> Nach der einmaligen Konto-Anmeldung startet Shadxw Minecraft direkt über Java. Fabric, Quilt, Forge und NeoForge werden als getrennte Startprofile vorbereitet. Mods lassen sich über den Mod-Kompatibilitäts-Resolver für die Zielversion neu auflösen.</div>
        </div>
        <div class="shard-stage" aria-hidden="true">
          <div class="shard-grid"></div>
          <div class="shard-crosshair"></div>
          <div class="shard-structure">
            <i class="shard-blade blade-one"></i><i class="shard-blade blade-two"></i><i class="shard-blade blade-three"></i><i class="shard-blade blade-four"></i>
            <span class="shard-monogram">S</span>
          </div>
          <div class="shard-data shard-data-top"><small>ACTIVE INSTANCE</small><strong>${escapeHtml(profile?.name || 'DEFAULT').toUpperCase()}</strong></div>
          <div class="shard-data shard-data-bottom"><small>SHADXW / CORE</small><strong>${connected ? 'ACCOUNT READY' : 'AWAITING LOGIN'}</strong></div>
          <div class="shard-scan-line"></div>
          <div class="shard-index">SX–0${state.profiles.findIndex(item => item.id === state.activeProfileId) + 1}</div>
        </div>
      </div>
      <div class="launch-bottomline"><span>01 / ACCOUNT</span><span class="bottomline-track"><i></i></span><span>02 / INSTANCE</span><span class="bottomline-state">${connected ? 'READY TO LAUNCH' : 'LOGIN REQUIRED'}</span></div>
    </section>
    <section class="instance-strip">
      <div class="strip-heading"><div><span class="section-overline">DEIN SETUP</span><h2>Aktive Instanz</h2></div><button class="text-button" id="home-open-versions">Versionen <span>↗</span></button></div>
      <div class="instance-grid">
        <button class="instance-cell" id="hero-profiles"><span class="instance-index">01</span><span class="instance-label">PROFIL</span><strong>${escapeHtml(profile?.name || 'Default')}</strong><small>Profil wechseln ↗</small></button>
        <button class="instance-cell" id="hero-versions"><span class="instance-index">02</span><span class="instance-label">MINECRAFT-VERSION</span><strong>${escapeHtml(versionLabel)}</strong><small>${isInstalled ? 'Installiert · bereit' : 'Wird beim Start installiert'}</small></button>
        <div class="instance-cell static-cell"><span class="instance-index">03</span><span class="instance-label">ACCOUNT</span><strong>${escapeHtml(accountLabel)}</strong><small>${connected ? 'Sitzung lokal sicher gespeichert' : 'Anmeldung erforderlich'}</small></div>
      </div>
    </section>
    <section class="installed-section">
      <div class="strip-heading"><div><span class="section-overline">INSTALLIERTE VERSIONEN</span><h2>Bibliothek <span class="count-chip">${installed.length}</span></h2></div><button class="text-button" id="manage-versions">Alle anzeigen <span>↗</span></button></div>
      <div class="installed-list">${installed.length ? installed.slice(0, 5).map((id, index) => `<div class="installed-row"><span class="installed-number">${String(index + 1).padStart(2, '0')}</span><strong>${escapeHtml(id)}</strong><span class="installed-type">MINECRAFT CORE</span><span class="installed-indicator"><i></i> READY</span><button class="row-select" data-use-version="${escapeHtml(id)}">ALS PROFIL NUTZEN</button></div>`).join('') : `<div class="installed-empty"><span class="empty-plus">＋</span><div><strong>Deine Bibliothek ist noch leer.</strong><small>Die erste Version wird beim Drücken auf Spielen installiert.</small></div><button class="text-button" id="home-empty-install">Katalog öffnen ↗</button></div>`}</div>
    </section>
  `;
}
function profilesPage() {
  return `
    <section class="page-intro page-enter"><div class="eyebrow muted">MINECRAFT / PROFILE</div><h1>Profile</h1><p>Getrennte Versionen, Modloader und Einstellungen für jedes Setup.</p></section>
    <section class="toolbar"><div class="search-wrap"><span>⌕</span><input id="profile-search" placeholder="Profile durchsuchen…" /></div><button class="button primary" id="new-profile"><span>＋</span> Neues Profil</button></section>
    <section class="profile-grid" id="profile-list">${state.profiles.map(profileCard).join('')}</section>
    <div class="info-strip"><span class="info-icon">ⓘ</span><span>Jedes Profil besitzt eigene Mods, Configs, Shader und Resourcepacks. Mods können zwischen Profilen über passende Modrinth-Releases übertragen werden.</span></div>
  `;
}

function profileCard(profile) {
  const active = profile.id === state.activeProfileId;
  return `<article class="profile-card ${active ? 'selected' : ''}" data-profile-name="${escapeHtml(profile.name.toLowerCase())}">
    <div class="profile-card-top"><div class="profile-symbol">${escapeHtml(profile.name.slice(0, 1).toUpperCase())}</div><span class="profile-badge ${active ? 'active' : ''}">${active ? 'AKTIV' : 'BEREIT'}</span></div>
    <h3>${escapeHtml(profile.name)}</h3><p>${escapeHtml(profile.version === 'latest-release' ? 'Neueste Release-Version' : profile.version)} <span>·</span> ${escapeHtml(profile.loader || 'Vanilla')}</p>
    <div class="profile-card-bottom"><button class="button ${active ? 'subtle' : 'outline'}" data-activate-profile="${escapeHtml(profile.id)}" ${active ? 'disabled' : ''}>${active ? 'Ausgewählt' : 'Aktivieren'}</button><button class="icon-button danger-quiet" data-delete-profile="${escapeHtml(profile.id)}" title="Profil löschen">⌫</button></div>
  </article>`;
}

function versionsPage() {
  const counts = versions.reduce((acc, version) => {
    acc[version.type] = (acc[version.type] || 0) + 1;
    return acc;
  }, {});
  const installedList = [...installedVersions].sort((a, b) => b.localeCompare(a, undefined, { numeric: true }));
  return `
    <section class="versions-heading page-enter">
      <div><div class="eyebrow muted">MINECRAFT JAVA EDITION <span class="heading-separator">/</span> VERSIONEN</div><h1>Versionen</h1><p>Offizielle Minecraft-Versionen herunterladen und deinen Profilen zuweisen.</p></div>
      <div class="catalog-total"><strong>${versions.length.toLocaleString('de-DE') || '—'}</strong><span>Versionen im Katalog</span><i class="${versions.length ? 'is-live' : ''}"></i></div>
    </section>
    ${installProgressPanel()}
    <section class="version-controls">
      <div class="search-wrap version-search"><span>⌕</span><input id="version-search" placeholder="Version suchen – z. B. 1.21.11 oder 1.8.9" /></div>
      <label class="filter-label" for="version-filter">VERSIONSTYP</label>
      <select id="version-filter"><option value="all">Alle Versionen</option><option value="release">Releases (${counts.release || 0})</option><option value="snapshot">Snapshots (${counts.snapshot || 0})</option><option value="old_beta">Old Beta (${counts.old_beta || 0})</option><option value="old_alpha">Old Alpha (${counts.old_alpha || 0})</option></select>
      <button class="button outline refresh-button" id="refresh-versions" title="Versionsmanifest aktualisieren">↻ Aktualisieren</button>
    </section>
    <div class="version-list-heading"><div><h2>Verfügbare Versionen</h2><p>Aus dem offiziellen Mojang-Versionsmanifest</p></div><span id="catalog-status" class="catalog-status"><i></i>${versions.length ? 'Katalog aktuell' : 'Katalog nicht geladen'}</span></div>
    <div class="version-table-wrap redesigned-version-table"><table class="version-table"><thead><tr><th>VERSION</th><th>TYP</th><th>VERÖFFENTLICHT</th><th>INSTALLATION</th><th></th></tr></thead><tbody id="version-list">${versionRows(versions.slice(0, 100))}</tbody></table><div id="version-empty" class="empty-state" ${versions.length ? 'hidden' : ''}><div>◷</div><strong>Versionsmanifest noch nicht geladen</strong><p>Rufe die offizielle Mojang-Versionsliste ab, um Minecraft-Versionen auszuwählen.</p><button class="button outline" id="load-versions-empty">Manifest laden</button></div></div>
    <div class="version-list-footer"><span>${installedList.length} Version(en) lokal installiert</span><span>Es werden maximal 160 Treffer gleichzeitig angezeigt.</span></div>
  `;
}

function installProgressPanel() {
  if (!installProgress || installProgress.stage === 'complete') return '';
  const progress = installProgress;
  const percent = Math.max(0, Math.min(100, Number(progress.percent || 0)));
  const title = progress.stage === 'complete' ? 'Installation abgeschlossen' : progress.stage === 'error' ? 'Installation fehlgeschlagen' : progress.stage === 'modloader' ? 'Modloader wird vorbereitet' : progress.stage === 'modloader-complete' ? 'Modloader bereit' : progress.stage === 'preparing' ? 'Installation wird vorbereitet' : 'Minecraft wird installiert';
  const status = progress.currentFile ? `Aktuelle Datei: ${progress.currentFile}` : (progress.message || 'Bitte warten …');
  return `<section class="version-install-panel ${progress.stage === 'complete' ? 'complete' : progress.stage === 'error' ? 'failed' : ''}">
    <div class="install-panel-top"><div><div class="eyebrow muted">SHADXW INSTALLER</div><strong>${escapeHtml(title)} · ${escapeHtml(progress.versionId || '')}</strong></div><span class="install-percent">${percent}%</span></div>
    <div class="install-progress-track"><span style="width:${percent}%"></span></div>
    <div class="install-panel-bottom"><span>${escapeHtml(status)}</span><span>${Number(progress.completedFiles || 0)} / ${Number(progress.totalFiles || 0)} Dateien · ${formatBytes(Number(progress.bytesDownloaded || 0))}</span></div>
  </section>`;
}

function versionRows(items) {
  return items.map(version => {
    const installed = installedVersions.has(version.id);
    const installing = installRunning && installProgress?.versionId === version.id;
    return `<tr>
      <td class="version-id-cell"><span class="version-game-mark">M</span><strong>${escapeHtml(version.id)}</strong></td>
      <td><span class="type-pill type-${escapeHtml(version.type)}">${escapeHtml(typeLabel(version.type))}</span></td>
      <td class="version-date-cell">${escapeHtml(formatDate(version.releaseTime))}</td>
      <td><span class="install-state ${installed ? 'is-installed' : installing ? 'is-installing' : ''}"><i></i>${installed ? 'Installiert' : installing ? 'Wird installiert' : 'Nicht installiert'}</span></td>
      <td class="version-actions"><button class="table-action" data-use-version="${escapeHtml(version.id)}" title="Als Version des aktiven Profils setzen">Für Profil wählen</button><button class="table-action install-action" data-install-version="${escapeHtml(version.id)}" ${installed || installRunning ? 'disabled' : ''}>${installed ? 'Installiert ✓' : installing ? 'Lädt …' : 'Installieren'}</button></td>
    </tr>`;
  }).join('');
}

function typeLabel(type) {
  return ({ release: 'Release', snapshot: 'Snapshot', old_beta: 'Old Beta', old_alpha: 'Old Alpha' })[type] || type;
}

function formatDate(value) {
  if (!value) return '—';
  const date = new Date(value);
  return Number.isNaN(date.valueOf()) ? '—' : new Intl.DateTimeFormat('de-DE', { day: '2-digit', month: 'short', year: 'numeric' }).format(date);
}

function modsPage() {
  const target = activeProfile();
  const sources = state.profiles.filter(profile => profile.id !== target?.id);
  if (!sources.some(profile => profile.id === modSourceProfileId)) modSourceProfileId = sources[0]?.id || '';
  const result = lastModConversionResult;
  const sourceOptions = sources.map(profile =>
    `<option value="${escapeHtml(profile.id)}" ${profile.id === modSourceProfileId ? 'selected' : ''}>${escapeHtml(profile.name)} · ${escapeHtml(profile.version)} · ${escapeHtml(profile.loader)}</option>`
  ).join('');
  const targetLabel = target
    ? `${escapeHtml(target.name)} · ${escapeHtml(target.version)} · ${escapeHtml(target.loader)}`
    : 'Kein Zielprofil';
  const resultMarkup = result ? `
    <section class="mod-conversion-result">
      <div class="mod-result-summary">
        <div><small>ÜBERTRAGENE MODS</small><strong>${result.converted.length}</strong></div>
        <div><small>NICHT ÜBERTRAGEN</small><strong>${result.skipped.length}</strong></div>
        <div><small>ZIEL</small><strong>${escapeHtml(result.minecraftVersion)} / ${escapeHtml(result.loader)}</strong></div>
      </div>
      ${result.converted.length ? `<div class="mod-result-group"><h3>Kompatible Dateien</h3><ul>${result.converted.map(name => `<li>${escapeHtml(name)}</li>`).join('')}</ul></div>` : ''}
      ${result.skipped.length ? `<div class="mod-result-group skipped"><h3>Manuell prüfen</h3><ul>${result.skipped.map(item => `<li><strong>${escapeHtml(item.fileName)}</strong><span>${escapeHtml(item.reason)}</span></li>`).join('')}</ul></div>` : ''}
      ${result.backupPath ? `<p class="mod-backup-note">Vorhandene Ziel-Mods gesichert unter <code>${escapeHtml(result.backupPath)}</code></p>` : ''}
    </section>` : '';
  return `
    <section class="page-intro page-enter"><div class="eyebrow muted">SHADXW / MOD COMPATIBILITY</div><h1>Mod-Kompatibilität</h1><p>Mods aus einem Profil für die Minecraft-Version und den Loader eines anderen Profils neu auflösen.</p></section>
    <section class="mod-converter-card">
      <div class="mod-converter-heading"><div><div class="eyebrow muted">AUTOMATISCHE VERSIONSANPASSUNG</div><h2>Profil übertragen</h2><p>Shadxw erkennt bekannte Modrinth-JARs über ihren Hash und lädt die passende Zielversion samt erforderlichen Abhängigkeiten.</p></div><span class="mod-converter-mark">↗</span></div>
      <div class="mod-converter-fields">
        <label><span>QUELLPROFIL</span><select id="mod-source-profile" ${sources.length ? '' : 'disabled'}>${sourceOptions || '<option value="">Kein Quellprofil vorhanden</option>'}</select></label>
        <div class="mod-converter-arrow">→</div>
        <div class="mod-converter-target"><span>ZIELPROFIL</span><strong>${targetLabel}</strong></div>
      </div>
      <div class="mod-converter-actions">
        <button class="button primary" id="convert-mods" ${!sources.length || modConversionRunning || target?.loader === 'Vanilla' ? 'disabled' : ''}>${modConversionRunning ? 'MODS WERDEN GEPRÜFT …' : 'MODS KOMPATIBEL ÜBERTRAGEN'} <span>→</span></button>
        <span class="mod-converter-state">${target?.loader === 'Vanilla' ? 'Wähle für das Zielprofil Fabric, Quilt, Forge oder NeoForge.' : 'Das Quellprofil bleibt unverändert.'}</span>
      </div>
      <div class="mod-converter-note"><strong>Wichtig</strong><span>Eine JAR wird nicht in Bytecode umgeschrieben. Für jede Mod sucht Shadxw eine echte Release-Datei, die exakt zur Ziel-Minecraft-Version und zum Ziel-Loader passt. Nicht auf Modrinth erkannte Dateien – etwa manche CurseForge- oder private Mods – werden nicht installiert und bleiben im Quellprofil erhalten.</span></div>
    </section>
    ${modConversionRunning ? '<div class="mod-conversion-running"><span class="mini-spinner"></span> Modrinth-Versionen und Abhängigkeiten werden geprüft …</div>' : ''}
    ${resultMarkup}
  `;
}

function settingsPage() {
  const settings = state.settings || defaultState.settings;
  return `
    <section class="page-intro page-enter"><div class="eyebrow muted">SHADXW / EINSTELLUNGEN</div><h1>Einstellungen</h1><p>Oberfläche, Sprache und Ingame-Darstellung konfigurieren.</p></section>
    <section class="settings-layout">
      <div class="settings-main">
        <article class="settings-card account-settings-card"><div class="settings-card-heading"><div><div class="eyebrow muted">KONTO / AUTHENTIFIZIERUNG</div><h3>Microsoft-Konto</h3></div><span class="setting-icon">◉</span></div>
          <div class="setting-row account-config-row"><div><strong>Application (Client) ID</strong><p>Öffentliche ID deiner eigenen Microsoft-App-Registrierung. Kein Passwort und kein Client Secret eintragen.</p></div><input id="microsoft-client-id" class="wide-input" type="text" autocomplete="off" spellcheck="false" placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" value="${escapeHtml(settings.microsoftClientId || '')}" /></div>
          <div class="feature-note"><span>ⓘ</span><p>Shadxw verwendet den offiziellen Microsoft Device-Code-Flow und speichert nur das Refresh-Token im Windows Credential Manager. Wichtig: Eine Entra-App-Registrierung allein garantiert keinen Minecraft-Login. Minecraft Services muss die Client-ID akzeptieren; sonst kommt HTTP 403 „Invalid app registration“. Shadxw verwendet keine fremden Launcher-IDs oder Sitzungstokens.</p></div>
          <div class="account-settings-actions"><span>${minecraftAccount ? `Verbunden als ${escapeHtml(minecraftAccount.username)}` : 'Noch kein Minecraft-Konto verbunden'}</span>${minecraftAccount ? '<button class="button outline" id="settings-logout-account">Abmelden</button>' : '<button class="button outline" id="settings-connect-account">Konto verbinden</button>'}</div>
        </article>
        <article class="settings-card"><div class="settings-card-heading"><div><div class="eyebrow muted">DARSTELLUNG</div><h3>Oberfläche</h3></div><span class="setting-icon">◐</span></div>
          <div class="setting-row"><div><strong>Akzentfarbe</strong><p>Die Highlight-Farbe im gesamten Launcher.</p></div><div class="color-options">${['#e8e8e8','#bdbdbd','#8a8a8a','#555555','#f7f7f7'].map(c => `<button class="color-swatch ${settings.accentColor === c ? 'chosen' : ''}" data-accent="${c}" style="--swatch:${c}" aria-label="Farbe ${c}"></button>`).join('')}<input type="color" id="custom-accent" value="${escapeHtml(settings.accentColor || '#e8e8e8')}" title="Eigene Farbe" /></div></div>
          <div class="setting-row"><div><strong>Sprache</strong><p>Sprache des Shadxw-Launchers.</p></div><select id="language-setting"><option value="de" ${settings.language === 'de' ? 'selected' : ''}>Deutsch</option><option value="en" ${settings.language === 'en' ? 'selected' : ''}>English</option></select></div>
        </article>
        <article class="settings-card"><div class="settings-card-heading"><div><div class="eyebrow muted">INGAME</div><h3>Motion Blur</h3></div><span class="setting-icon">◌</span></div>
          <div class="motion-preview"><div class="motion-lines"><span></span><span></span><span></span><span></span><span></span></div><div class="motion-preview-copy"><span>SHADXW VISUAL ENGINE</span><strong>Soft motion.<br/>Stable frames.</strong><small>Entwickelt für Low-End-Systeme.</small></div><div class="motion-toggle-wrap"><label class="switch"><input id="motion-blur-enabled" type="checkbox" ${settings.motionBlurEnabled ? 'checked' : ''}/><span></span></label><small>${settings.motionBlurEnabled ? 'VORGEMERKT' : 'AUS'}</small></div></div>
          <div class="setting-row"><div><strong>Qualitätsprofil</strong><p>Performance zuerst, ohne unnötige Render-Pässe.</p></div><select id="motion-blur-quality"><option value="performance" ${settings.motionBlurQuality === 'performance' ? 'selected' : ''}>Low-End · Performance</option><option value="balanced" ${settings.motionBlurQuality === 'balanced' ? 'selected' : ''}>Balanced</option><option value="quality" ${settings.motionBlurQuality === 'quality' ? 'selected' : ''}>High Quality</option></select></div>
          <div class="setting-row range-row"><div><strong>Stärke</strong><p>Zurückhaltender Blur statt starkem Nachziehen.</p></div><div class="range-control"><input id="motion-blur-intensity" type="range" min="5" max="55" step="1" value="${Number(settings.motionBlurIntensity ?? 22)}"/><output id="motion-blur-output">${Number(settings.motionBlurIntensity ?? 22)}%</output></div></div>
          <div class="feature-note"><span>ⓘ</span><p>Diese Optionen werden in Phase 1 gespeichert. Der eigentliche Motion-Blur-Renderer kommt mit dem Ingame-Client in Phase 3. Im Performance-Profil ist er auf einen leichten Effekt und möglichst wenige zusätzliche Render-Schritte ausgelegt.</p></div>
        </article>
      </div>
      <aside class="settings-side"><div class="settings-side-card"><div class="side-orbit">S</div><div class="eyebrow">SHADXW CLIENT</div><h3>Dein Client.<br/><span>Deine Einstellungen.</span></h3><p>Diese Optionen gelten für die Launcher-Oberfläche. Ingame-Funktionen werden separat ergänzt.</p><div class="side-spec"><span>VERSION</span><strong>0.5.5 DEV</strong></div><div class="side-spec"><span>FRAMEWORK</span><strong>TAURI 2 · RUST</strong></div><div class="side-spec"><span>PLATFORM</span><strong>WINDOWS 11</strong></div></div></aside>
    </section>
    <div class="settings-save-bar"><span id="settings-saved-state">Änderungen werden lokal gespeichert.</span><button class="button primary" id="save-settings">Einstellungen speichern <span>→</span></button></div>
  `;
}

function bindPageEvents() {
  $('#hero-profiles')?.addEventListener('click', () => navigate('profiles'));
  $('#hero-versions')?.addEventListener('click', () => navigate('versions'));
  $('#home-open-versions')?.addEventListener('click', () => navigate('versions'));
  $('#home-play')?.addEventListener('click', onHomePlay);
  $('#home-install')?.addEventListener('click', onHomePlay);
  $('#home-empty-install')?.addEventListener('click', () => navigate('versions'));
  $('#home-open-profiles')?.addEventListener('click', () => navigate('profiles'));
  $('#home-open-settings')?.addEventListener('click', () => navigate('settings'));
  $('#manage-profiles')?.addEventListener('click', () => navigate('profiles'));
  $('#manage-installed')?.addEventListener('click', () => navigate('versions'));
  $('#manage-versions')?.addEventListener('click', () => navigate('versions'));
  $('#mod-source-profile')?.addEventListener('change', event => { modSourceProfileId = event.target.value; });
  $('#convert-mods')?.addEventListener('click', runModConversion);
  $('#new-profile')?.addEventListener('click', showCreateProfileModal);
  $('#profile-search')?.addEventListener('input', event => {
    const query = event.target.value.toLowerCase();
    $$('.profile-card').forEach(card => card.hidden = !card.dataset.profileName.includes(query));
  });
  $$('[data-activate-profile]').forEach(button => button.addEventListener('click', () => activateProfile(button.dataset.activateProfile)));
  $$('[data-delete-profile]').forEach(button => button.addEventListener('click', () => deleteProfile(button.dataset.deleteProfile)));
  $('#refresh-versions')?.addEventListener('click', loadVersions);
  $('#load-versions-empty')?.addEventListener('click', loadVersions);
  $('#version-search')?.addEventListener('input', filterVersions);
  $('#version-filter')?.addEventListener('change', filterVersions);
  $$('[data-use-version]').forEach(button => button.addEventListener('click', () => chooseVersion(button.dataset.useVersion)));
  $$('[data-install-version]').forEach(button => button.addEventListener('click', () => installVersion(button.dataset.installVersion)));
  $$('[data-accent]').forEach(button => button.addEventListener('click', () => { state.settings.accentColor = button.dataset.accent; $('#custom-accent').value = button.dataset.accent; applyAccent(); $$('.color-swatch').forEach(el => el.classList.toggle('chosen', el.dataset.accent === button.dataset.accent)); }));
  $('#custom-accent')?.addEventListener('input', event => { state.settings.accentColor = event.target.value; applyAccent(); });
  $('#motion-blur-intensity')?.addEventListener('input', event => { $('#motion-blur-output').textContent = `${event.target.value}%`; });
  $('#save-settings')?.addEventListener('click', saveSettings);
  $('#connect-account')?.addEventListener('click', connectMicrosoftAccount);
  $('#settings-connect-account')?.addEventListener('click', connectMicrosoftAccount);
  $('#logout-account')?.addEventListener('click', logoutMicrosoftAccount);
  $('#settings-logout-account')?.addEventListener('click', logoutMicrosoftAccount);
}

function showCreateProfileModal() {
  $('#modal-root').innerHTML = `<div class="modal-backdrop" id="modal-backdrop"><div class="modal-card"><button class="modal-close" id="close-modal">×</button><div class="eyebrow muted">PROFIL ANLEGEN</div><h2>Profil erstellen</h2><p>Gib deinem Setup einen Namen und wähle eine Startversion.</p><label class="field-label" for="new-profile-name">PROFILNAME</label><input id="new-profile-name" class="modal-input" maxlength="32" placeholder="z. B. PvP 1.8.9" autofocus/><label class="field-label" for="new-profile-version">MINECRAFT VERSION</label><select id="new-profile-version" class="modal-input"><option value="latest-release">Neueste Release-Version</option>${versions.filter(v => v.type === 'release').slice(0, 40).map(v => `<option value="${escapeHtml(v.id)}">${escapeHtml(v.id)}</option>`).join('')}</select><label class="field-label" for="new-profile-loader">MODLOADER</label><select id="new-profile-loader" class="modal-input"><option>Vanilla</option><option>Fabric</option><option>Quilt</option><option>Forge</option><option>NeoForge</option></select><div class="modal-actions"><button class="button outline" id="cancel-modal">Abbrechen</button><button class="button primary" id="create-profile-confirm">Profil erstellen <span>→</span></button></div></div></div>`;
  const close = () => $('#modal-root').innerHTML = '';
  $('#close-modal').addEventListener('click', close); $('#cancel-modal').addEventListener('click', close);
  $('#modal-backdrop').addEventListener('click', e => { if (e.target.id === 'modal-backdrop') close(); });
  $('#create-profile-confirm').addEventListener('click', async () => {
    const name = $('#new-profile-name').value.trim();
    if (!name) return toast('Bitte gib einen Profilnamen ein.', 'error');
    try {
      state = await call('create_profile', { name, version: $('#new-profile-version').value, loader: $('#new-profile-loader').value });
      close(); renderPage(); toast(`Profil „${name}“ wurde erstellt.`);
    } catch (error) {
      if (!isTauri) {
        const profile = { id: crypto.randomUUID(), name, version: $('#new-profile-version').value, loader: $('#new-profile-loader').value };
        state.profiles.push(profile); state.activeProfileId = profile.id; localStorage.setItem('shadxw-preview-state', JSON.stringify(state));
        close(); renderPage(); toast(`Profil „${name}“ lokal in der Vorschau erstellt.`); return;
      }
      toast(error.message, 'error');
    }
  });
  $('#new-profile-name').focus();
}

async function activateProfile(id) {
  try { state = await call('set_active_profile', { profileId: id }); }
  catch (error) {
    if (isTauri) return toast(error.message, 'error');
    state.activeProfileId = id; localStorage.setItem('shadxw-preview-state', JSON.stringify(state));
  }
  renderPage(); toast('Aktives Profil gewechselt.');
}

async function deleteProfile(id) {
  const profile = state.profiles.find(p => p.id === id);
  if (!profile || !confirm(`Profil „${profile.name}“ wirklich löschen?`)) return;
  try { state = await call('delete_profile', { profileId: id }); }
  catch (error) {
    if (isTauri) return toast(error.message, 'error');
    if (state.profiles.length <= 1) return toast('Das letzte Profil kann nicht gelöscht werden.', 'error');
    state.profiles = state.profiles.filter(p => p.id !== id);
    if (state.activeProfileId === id) state.activeProfileId = state.profiles[0].id;
    localStorage.setItem('shadxw-preview-state', JSON.stringify(state));
  }
  renderPage(); toast('Profil gelöscht.');
}

async function loadInstalledVersions() {
  if (!isTauri) return;
  try {
    const installed = await call('get_installed_minecraft_versions');
    installedVersions = new Set(installed);
  } catch (error) {
    toast(error.message || 'Installierte Versionen konnten nicht gelesen werden.', 'error');
  }
}

async function loadVersions() {
  const status = $('#catalog-status');
  if (status) status.textContent = 'LADE MANIFEST …';
  try {
    versions = await call('get_minecraft_versions');
    await loadInstalledVersions();
    renderPage();
    toast(`${versions.length.toLocaleString('de-DE')} Minecraft-Versionen geladen.`);
  } catch (error) {
    if (isTauri) {
      if (status) status.textContent = 'FEHLER BEIM LADEN';
      toast(error.message || 'Versionsmanifest konnte nicht geladen werden.', 'error');
    } else {
      toast('Im Browser-Vorschaumodus ist das Mojang-Manifest nicht angebunden.', 'error');
    }
  }
}

function filterVersions() {
  const query = ($('#version-search')?.value || '').trim().toLowerCase();
  const type = $('#version-filter')?.value || 'all';
  const filtered = versions.filter(version => version.id.toLowerCase().includes(query) && (type === 'all' || version.type === type));
  $('#version-list').innerHTML = versionRows(filtered.slice(0, 160));
  $('#version-empty').hidden = filtered.length !== 0;
  bindVersionRowEvents();
}

function bindVersionRowEvents() {
  $$('[data-use-version]').forEach(button => button.addEventListener('click', () => chooseVersion(button.dataset.useVersion)));
  $$('[data-install-version]').forEach(button => button.addEventListener('click', () => installVersion(button.dataset.installVersion)));
}

function formatBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 MB';
  const units = ['B', 'KB', 'MB', 'GB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit += 1; }
  return `${value.toFixed(unit > 0 ? 1 : 0)} ${units[unit]}`;
}

function updateInstallProgress(payload) {
  installProgress = payload;
  if (payload.stage === 'complete' || payload.stage === 'error') installRunning = false;
  if (activePage === 'home') {
    if (payload.stage === 'modloader' && !$('.home-install-progress')) renderPage();
    const percent = Math.max(0, Math.min(100, Number(payload.percent || 0)));
    const bar = $('.home-install-progress-bar');
    if (bar) bar.style.width = `${percent}%`;
    const label = $('.home-progress-percent');
    if (label) label.textContent = `${percent}%`;
    const message = $('.home-progress-message');
    if (message) message.textContent = payload.currentFile || payload.message || 'Installer arbeitet …';
    if (payload.stage === 'complete' || payload.stage === 'error') renderPage();
  }
  if (activePage === 'versions') {
    const existing = $('.version-install-panel');
    const markup = installProgressPanel();
    if (existing) existing.outerHTML = markup;
    else if (markup) $('.version-stats')?.insertAdjacentHTML('afterend', markup);
    if (payload.stage === 'complete') {
      installedVersions.add(payload.versionId);
      filterVersions();
    }
  }
}

async function runModConversion() {
  if (!isTauri) return toast('Die Mod-Konvertierung benötigt den Shadxw Desktop-Core.', 'error');
  const sourceProfileId = $('#mod-source-profile')?.value || modSourceProfileId;
  const targetProfileId = activeProfile()?.id;
  if (!sourceProfileId || !targetProfileId) return toast('Wähle ein Quell- und Zielprofil.', 'error');
  if (sourceProfileId === targetProfileId) return toast('Quell- und Zielprofil müssen unterschiedlich sein.', 'error');
  modSourceProfileId = sourceProfileId;
  modConversionRunning = true;
  lastModConversionResult = null;
  renderPage();
  try {
    lastModConversionResult = await call('convert_profile_mods', { sourceProfileId, targetProfileId });
    const count = lastModConversionResult.converted?.length || 0;
    toast(count ? `${count} Mod-Dateien wurden für das Zielprofil vorbereitet.` : 'Keine kompatiblen Mod-Dateien gefunden.', count ? 'info' : 'error');
  } catch (error) {
    toast(error.message || 'Mod-Kompatibilitätsprüfung fehlgeschlagen.', 'error');
  } finally {
    modConversionRunning = false;
    renderPage();
  }
}

async function installVersion(versionId) {
  if (!isTauri) return toast('Die Installation benötigt den Shadxw Desktop-Core.', 'error');
  if (installRunning) return toast('Es läuft bereits eine Minecraft-Installation.', 'error');
  if (installedVersions.has(versionId)) return toast(`${versionId} ist bereits installiert.`);
  installRunning = true;
  installProgress = { versionId, stage: 'preparing', message: 'Installer wird gestartet …', currentFile: '', completedFiles: 0, totalFiles: 0, percent: 0 };
  if (activePage === 'versions' || activePage === 'home') renderPage();
  try {
    const result = await call('install_minecraft_version', { versionId });
    installedVersions.add(versionId);
    installRunning = false;
    installProgress = {
      versionId, stage: 'complete', message: `Installation abgeschlossen · ${result.downloadedFiles} Dateien geladen, ${result.cachedFiles} aus Cache übernommen`,
      currentFile: '', completedFiles: result.downloadedFiles, totalFiles: result.downloadedFiles,
      percent: 100, bytesDownloaded: 0, totalBytes: 0
    };
    if (activePage === 'versions' || activePage === 'home') renderPage();
    const javaHint = result.javaMajorVersion ? ` · benötigt Java ${result.javaMajorVersion}` : '';
    toast(`Minecraft ${versionId} wurde installiert${javaHint}.`);
  } catch (error) {
    installRunning = false;
    installProgress = { versionId, stage: 'error', message: error.message || 'Installation fehlgeschlagen.', currentFile: '', completedFiles: 0, totalFiles: 0, percent: 0 };
    if (activePage === 'versions' || activePage === 'home') renderPage();
    toast(error.message || `Minecraft ${versionId} konnte nicht installiert werden.`, 'error');
  }
}

async function onHomePlay() {
  const profile = activeProfile();
  const versionId = selectedProfileVersion(profile);
  if (!versionId) {
    navigate('versions');
    toast('Versionsmanifest wird geladen. Wähle anschließend eine Release-Version.');
    return;
  }
  if (!minecraftAccount) {
    const connected = await connectMicrosoftAccount();
    if (!connected) return;
  }
  if (!installedVersions.has(versionId)) {
    await installVersion(versionId);
    if (installedVersions.has(versionId)) {
      renderPage();
      await launchMinecraft();
    }
    return;
  }
  await launchMinecraft();
}

async function connectMicrosoftAccount() {
  if (!isTauri) return toast('Die Microsoft-Anmeldung benötigt die Shadxw-Desktop-App.', 'error');
  if (loginInProgress) return false;
  const clientId = ($('#microsoft-client-id')?.value || state.settings?.microsoftClientId || '').trim();
  if (!clientId) {
    navigate('settings');
    toast('Trage zuerst deine Microsoft Application (Client) ID in den Einstellungen ein.', 'error');
    return false;
  }
  loginInProgress = true;
  loginCancelled = false;
  try {
    const challenge = await call('begin_login', { clientId });
    $('#modal-root').innerHTML = `
      <div class="modal-backdrop" id="login-modal-backdrop">
        <div class="modal-card login-modal-card">
          <div class="eyebrow muted">SHADXW / MICROSOFT AUTH</div>
          <h2>Einmal verbinden.<br/><span>Danach direkt spielen.</span></h2>
          <p>Microsoft hat diesen Einmal-Code für genau diese Anmeldung erzeugt. Öffne nur die unten angezeigte Microsoft-Adresse, gib den Code dort ein und bestätige die Anfrage.</p>
          <div class="device-code-panel"><small>DEIN EINMAL-CODE</small><strong id="device-login-code">${escapeHtml(challenge.userCode)}</strong></div>
          <a class="device-login-link" href="${escapeHtml(challenge.verificationUri)}" target="_blank" rel="noreferrer">${escapeHtml(challenge.verificationUri)}</a>
          <div class="device-login-wait"><span class="mini-spinner"></span><span id="device-login-state">Warte auf Microsoft-Bestätigung …</span></div>
          <div class="modal-actions"><button class="button outline" id="cancel-device-login">Abbrechen</button><button class="button primary" id="copy-device-code">Code kopieren</button></div>
          <small class="device-login-note">Shadxw liest keine Passwörter. Die Anmeldung erfolgt direkt bei Microsoft.</small>
        </div>
      </div>`;
    $('#copy-device-code')?.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(challenge.userCode);
        toast('Anmeldecode kopiert.');
      } catch {
        toast(`Dein Code: ${challenge.userCode}`);
      }
    });
    $('#cancel-device-login')?.addEventListener('click', async () => {
      loginCancelled = true;
      try { await call('cancel_login'); } catch { /* ignore cancellation race */ }
      $('#modal-root').innerHTML = '';
    });

    const deadline = Date.now() + (Number(challenge.expiresIn) * 1000);
    let intervalMs = Math.max(5, Number(challenge.interval || 5)) * 1000;
    while (Date.now() < deadline && !loginCancelled) {
      await new Promise(resolve => window.setTimeout(resolve, intervalMs));
      if (loginCancelled) return false;
      const result = await call('poll_login');
      if (result.status === 'complete' && result.account) {
        minecraftAccount = result.account;
        $('#modal-root').innerHTML = '';
        updateBrandBadge();
        renderPage();
        toast(`Minecraft-Konto ${minecraftAccount.username} ist verbunden.`);
        return true;
      }
      if (result.interval) intervalMs = Math.max(intervalMs, Number(result.interval) * 1000);
    }
    if (loginCancelled) return false;
    throw new Error('Der Microsoft-Anmeldecode ist abgelaufen. Bitte starte die Anmeldung erneut.');
  } catch (error) {
    try { await call('cancel_login'); } catch { /* ignore */ }
    $('#modal-root').innerHTML = '';
    let diagnosticHint = '';
    try {
      const path = await call('get_auth_diagnostics_path');
      diagnosticHint = ` Diagnoseprotokoll: ${path}`;
    } catch { /* diagnostics path is optional */ }
    toast((error.message || 'Microsoft-Anmeldung fehlgeschlagen.') + diagnosticHint, 'error');
    return false;
  } finally {
    loginInProgress = false;
  }
}

async function logoutMicrosoftAccount() {
  if (!isTauri) return;
  try {
    await call('logout');
    minecraftAccount = null;
    updateBrandBadge();
    renderPage();
    toast('Minecraft-Konto wurde von diesem Gerät abgemeldet.');
  } catch (error) {
    toast(error.message || 'Konto konnte nicht abgemeldet werden.', 'error');
  }
}

async function launchMinecraft() {
  if (!isTauri) return toast('Der direkte Spielstart benötigt die installierte Shadxw-Desktop-App.', 'error');
  if (launchRunning || installRunning) return;
  const profile = activeProfile();
  launchRunning = true;
  renderPage();
  try {
    const result = await call('launch_minecraft');
    toast(`Minecraft ${result.versionId} wurde gestartet · ${result.profileName}.`);
  } catch (error) {
    if ((error.message || '').includes('Sitzung ist abgelaufen')) {
      minecraftAccount = null;
      try { await call('logout'); } catch { /* session may already be cleared */ }
      updateBrandBadge();
    }
    toast(error.message || 'Minecraft konnte nicht gestartet werden.', 'error');
  } finally {
    launchRunning = false;
    renderPage();
  }
}
async function setupInstallProgressListener() {
  if (!isTauri) return;
  try {
    await listen('minecraft-install-progress', event => updateInstallProgress(event.payload));
  } catch (error) {
    console.warn('Installationsfortschritt konnte nicht verbunden werden:', error);
  }
}

async function chooseVersion(version) {
  const profile = activeProfile();
  if (!profile) return;
  try { state = await call('set_profile_version', { profileId: profile.id, version }); }
  catch (error) {
    if (isTauri) return toast(error.message, 'error');
    profile.version = version; localStorage.setItem('shadxw-preview-state', JSON.stringify(state));
  }
  toast(`${version} wurde für „${profile.name}“ ausgewählt.`);
  navigate('profiles');
}

async function saveSettings() {
  const settings = {
    ...state.settings,
    language: $('#language-setting').value,
    accentColor: $('#custom-accent').value,
    motionBlurEnabled: $('#motion-blur-enabled').checked,
    motionBlurQuality: $('#motion-blur-quality').value,
    motionBlurIntensity: Number($('#motion-blur-intensity').value),
    microsoftClientId: ($('#microsoft-client-id')?.value || '').trim()
  };
  try { state = await call('save_settings', { settings }); }
  catch (error) {
    if (isTauri) return toast(error.message, 'error');
    state.settings = settings; localStorage.setItem('shadxw-preview-state', JSON.stringify(state));
  }
  applyAccent(); $('#settings-saved-state').textContent = 'Gespeichert · gerade eben'; toast('Einstellungen gespeichert.');
}

async function boot() {
  const cached = localStorage.getItem('shadxw-preview-state');
  if (!isTauri && cached) { try { state = JSON.parse(cached); } catch { /* ignore invalid preview cache */ } }
  await refreshState();
  if (isTauri) {
    try { minecraftAccount = await call('get_account_status'); } catch { minecraftAccount = null; }
  }
  renderPage();
  if (isTauri) {
    await setupInstallProgressListener();
    await loadInstalledVersions();
    renderPage();
    loadVersions();
  }
}

$$('.nav-item[data-page]').forEach(button => button.addEventListener('click', () => navigate(button.dataset.page)));
$('#open-settings').addEventListener('click', () => navigate('settings'));
boot();
