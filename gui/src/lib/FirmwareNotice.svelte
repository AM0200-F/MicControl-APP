<script>
  // A slim bar above the device panel. It says when there's a newer Mic
  // Control (desktop), or when DJI has newer firmware for the connected
  // receiver or transmitters (see firmwareCheck.js), or, once, asks whether to
  // check online for versions released after this copy of the app.
  import { listen } from "@tauri-apps/api/event";
  import { t } from "./i18n.js";
  import { table, online, ignored, updatesFor, ignore, setOnline, appUpdate, ONLINE_URL } from "./firmwareCheck.js";
  import { openFirmwarePage, appUpdateInstall, openAppPage } from "./api.js";

  // `desktop`: the app can update itself, so the question covers it too.
  let { status, onwizard = null, desktop = false } = $props();

  // ---- Mic Control itself ----
  const app = $derived($appUpdate && !$ignored.includes(`app@${$appUpdate.version}`) ? $appUpdate : null);
  const recording = $derived((status?.tx ?? []).some((tx) => tx?.settings?.record === "on"));
  /** null, or { done, total, installing } while updating. */
  let progress = $state(null);
  let failed = $state("");

  async function updateApp() {
    failed = "";
    progress = { done: 0, total: null, installing: false };
    const off = await listen("app-update-progress", (e) => (progress = e.payload));
    try {
      await appUpdateInstall(); // restarts the app on success
    } catch (e) {
      failed = String(e?.message ?? e);
      progress = null;
    } finally {
      off();
    }
  }
  const percent = $derived(progress?.total ? Math.min(100, Math.floor((progress.done / progress.total) * 100)) : null);

  const updates = $derived(updatesFor(status, $table, $ignored));
  const host = new URL(ONLINE_URL).host;

  const unitName = (u) => (u.unit === "rx" ? $t("Receiver") : `TX${u.slot + 1}`);
  // Units on the same product and version go in one entry: "Receiver, TX1, TX2".
  const groups = $derived(
    Object.values(
      updates.reduce((acc, u) => {
        const key = `${u.product}|${u.installed}|${u.latest}`;
        (acc[key] ??= { ...u, units: [] }).units.push(unitName(u));
        return acc;
      }, {}),
    ).map((g) => ({ ...g, label: g.units.join(", ") })),
  );
  // Mic 2 and Mic (2021) take a file, which the wizard installs (desktop only).
  const byFile = $derived(updates.find((u) => u.update === "file") ?? null);
  const mimo = $derived(updates.some((u) => u.update === "mimo"));

  function dismiss() {
    for (const u of updates) ignore(u.product, u.latest);
  }
</script>

{#if app}
  <div class="fw-bar app" role="status">
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path d="M12 4v11m0 0l-4.5-4.5M12 15l4.5-4.5M5 19h14" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
    <span>
      {#if progress?.installing}
        {$t("Installing Mic Control {version}…", { version: app.version })}
      {:else if progress}
        {percent == null
          ? $t("Downloading Mic Control {version}…", { version: app.version })
          : $t("Downloading Mic Control {version}… {percent}%", { version: app.version, percent })}
      {:else if failed}
        {$t("The update didn't work: {error}", { error: failed })}
      {:else}
        {$t("Mic Control {version} is available (you have {current}).", { version: app.version, current: app.current })}
      {/if}
    </span>
    {#if !progress}
      <button onclick={() => openAppPage("changelog").catch(() => {})}>{$t("What's new")}</button>
      {#if app.install && !failed}
        <button
          class="primary"
          disabled={recording}
          title={recording ? $t("Stop recording first") : null}
          onclick={updateApp}>{$t("Update and restart")}</button
        >
      {:else}
        <button class="primary" onclick={() => openAppPage("download").catch(() => {})}>{$t("Download")}</button>
      {/if}
      <button class="x" onclick={() => ignore("app", app.version)} aria-label={$t("Hide until the next version")} title={$t("Hide until the next version")}>
        <svg width="10" height="10" viewBox="0 0 12 12" aria-hidden="true"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" /></svg>
      </button>
    {/if}
  </div>
{:else if updates.length}
  <div class="fw-bar" role="status">
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path d="M12 4v11m0 0l-4.5-4.5M12 15l4.5-4.5M5 19h14" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
    <span>
      {#if groups.length === 1}
        {$t("{unit} · {name}: DJI firmware {latest} is available (installed: {installed}).", {
          unit: groups[0].label,
          name: groups[0].name,
          latest: groups[0].latest,
          installed: groups[0].installed,
        })}
      {:else}
        {$t("New DJI firmware: {list}.", {
          list: groups.map((g) => `${g.label} ${g.latest} (${$t("installed: {installed}", { installed: g.installed })})`).join(" · "),
        })}
      {/if}
      {#if mimo}{" "}{$t("Update it with the DJI Mimo app.")}{/if}
    </span>
    {#if byFile && onwizard}
      <button onclick={() => onwizard(byFile.product)}>{$t("Update…")}</button>
    {/if}
    <button onclick={() => openFirmwarePage(updates[0].product).catch(() => {})}>{$t("What's new")}</button>
    <button class="x" onclick={dismiss} aria-label={$t("Hide until the next version")} title={$t("Hide until the next version")}>
      <svg width="10" height="10" viewBox="0 0 12 12" aria-hidden="true"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" /></svg>
    </button>
  </div>
{:else if $online === null && status?.connected}
  <div class="fw-bar ask" role="status">
    <span>
      {#if desktop}
        {$t("Check online for updates? Once a day the app downloads a short list of versions (Mic Control and DJI firmware) from {host}. Nothing about you or your microphones is sent.", { host })}
      {:else}
        {$t("Check online for new DJI firmware? Once a day the app downloads a short list of versions from {host}. Nothing about you or your microphones is sent.", { host })}
      {/if}
    </span>
    <button onclick={() => setOnline(true)}>{$t("Check online")}</button>
    <button class="plain" onclick={() => setOnline(false)}>{$t("No, thanks")}</button>
  </div>
{/if}

<style>
  .fw-bar {
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 12px 7px 16px;
    background: color-mix(in srgb, var(--warn) 12%, var(--bg));
    border-bottom: 1px solid color-mix(in srgb, var(--warn) 30%, transparent);
    color: var(--text);
    font-size: 12.5px;
  }
  .fw-bar.ask {
    background: var(--panel);
    border-bottom-color: var(--line2);
  }
  .fw-bar > svg {
    color: var(--warn);
    flex: 0 0 auto;
  }
  .fw-bar.app {
    background: color-mix(in srgb, var(--accent) 10%, var(--bg));
    border-bottom-color: color-mix(in srgb, var(--accent) 28%, transparent);
  }
  .fw-bar.app > svg {
    color: var(--accent);
  }
  .primary {
    border-color: transparent;
    background: var(--accent);
    color: var(--accent-contrast);
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  span {
    flex: 1 1 auto;
    line-height: 1.4;
  }
  button {
    flex: 0 0 auto;
    height: 26px;
    padding: 0 12px;
    border: 1px solid var(--line2);
    border-radius: 8px;
    background: var(--panel);
    color: var(--text);
    font-size: 12px;
    font-weight: 500;
  }
  .plain {
    border-color: transparent;
    background: transparent;
    color: var(--dim);
  }
  .x {
    width: 26px;
    padding: 0;
    display: grid;
    place-items: center;
    border-color: transparent;
    background: transparent;
    color: var(--dim);
  }
  .x:hover,
  .plain:hover {
    color: var(--text);
  }
  @media (max-width: 640px) {
    .fw-bar {
      flex-wrap: wrap;
    }
    span {
      flex-basis: 100%;
    }
  }
</style>
