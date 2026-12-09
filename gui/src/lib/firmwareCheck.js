// Is there newer DJI firmware for the connected microphones, or a newer
// Mic Control (desktop)?
//
// The latest versions come from DJI's release notes and ship with the app
// (firmware-latest.json). If the user allows it, the app also fetches the same
// file from miccontrol.app at most once a day, so it learns about firmware
// released after the app was built. That request carries nothing about the
// user or their microphones. Everything else stays in localStorage.
//
// The receiver is looked up by the app's model id, each transmitter by the
// product name it reports (a Mobile Receiver can carry Mic 2 transmitters).
//
// The same switch covers the app itself on desktop: once a day the Rust side
// reads miccontrol.app/app-update.json (`app_update_check`, see update.rs).
import { writable } from "svelte/store";
import { getVersion } from "@tauri-apps/api/app";
import bundled from "./firmware-latest.json";
import { appUpdateCheck } from "./api.js";

export const ONLINE_URL = "https://miccontrol.app/firmware.json";
const PREF_KEY = "djimic.firmware.online"; // "on" | "off" | unset (not asked yet)
const CACHE_KEY = "djimic.firmware.cache"; // { fetched, data }
const IGNORED_KEY = "djimic.firmware.ignored"; // ["mic-3@03.01.00.10", "app@1.9.0", …]
const APP_KEY = "djimic.app.update"; // { fetched, data: { version, current, date, install } | null }
const DAY_MS = 24 * 60 * 60 * 1000;

/** Products the app has a downloads page for (see `open_firmware_page`). */
const PRODUCTS = new Set(["mic-3", "mic-mini", "mobile-rx", "mic-2", "mic-1"]);
const VERSION = /^\d{2}\.\d{2}\.\d{2}\.\d{2}$/;

function read(key, fallback) {
  try {
    const v = localStorage.getItem(key);
    return v == null ? fallback : JSON.parse(v);
  } catch {
    return fallback;
  }
}

function write(key, value) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Storage unavailable: lasts for this session only.
  }
}

/** "03.01.00.10" → [3, 1, 0, 10]; null when it isn't a firmware version. */
export function parse(v) {
  const s = String(v ?? "").replace(/^v/i, "");
  return VERSION.test(s) ? s.split(".").map(Number) : null;
}

/** Is `latest` newer than `installed`? False when either is unknown. */
export function newer(installed, latest) {
  const a = parse(installed);
  const b = parse(latest);
  if (!a || !b) return false;
  for (let i = 0; i < 4; i++) if (a[i] !== b[i]) return b[i] > a[i];
  return false;
}

/**
 * Keep only well-formed entries of a downloaded table; null when it isn't
 * one. Products the app doesn't know are dropped.
 */
export function sanitize(data) {
  if (!data || data.schema !== 1 || typeof data.updated !== "string") return null;
  const products = {};
  for (const [id, p] of Object.entries(data.products ?? {})) {
    if (!PRODUCTS.has(id) || !p || !VERSION.test(p.version) || !["mimo", "file"].includes(p.update)) continue;
    products[id] = {
      name: String(p.name ?? id).slice(0, 60),
      version: p.version,
      date: /^\d{4}-\d{2}-\d{2}$/.test(p.date) ? p.date : null,
      update: p.update,
    };
  }
  const links = (map) =>
    Object.fromEntries(Object.entries(map ?? {}).filter(([k, v]) => typeof k === "string" && products[v]));
  return { schema: 1, updated: data.updated, products, receivers: links(data.receivers), transmitters: links(data.transmitters) };
}

/** The table with the later `updated` date. */
const fresher = (a, b) => (b && b.updated > a.updated ? b : a);

const BUNDLED = sanitize(bundled);

function initialOnline() {
  const v = read(PREF_KEY, null);
  return v === "on" || v === "off" ? v : null;
}

let pref = initialOnline();

function initialTable() {
  if (pref !== "on") return BUNDLED;
  return fresher(BUNDLED, sanitize(read(CACHE_KEY, null)?.data));
}

/** The table in use: the bundled one, or a newer download. */
export const table = writable(initialTable());
/** "on", "off", or null while the user hasn't been asked. */
export const online = writable(pref);
/** Versions the user chose to hide, as "product@version". */
export const ignored = writable(read(IGNORED_KEY, []));

export function setOnline(on) {
  const v = on ? "on" : "off";
  pref = v;
  write(PREF_KEY, v);
  online.set(v);
  if (on) {
    refresh();
    if (appChecks) refreshApp();
  } else {
    table.set(BUNDLED);
    appUpdate.set(null);
  }
}

/** Hide the notice for this version of a product. */
export function ignore(product, version) {
  ignored.update((list) => {
    const next = [...new Set([...list, `${product}@${version}`])].slice(-50);
    write(IGNORED_KEY, next);
    return next;
  });
}

/** Fetch the online table if allowed and the cached copy is a day old. */
export async function refresh(force = false) {
  if (pref !== "on") return;
  const cache = read(CACHE_KEY, null);
  if (!force && cache?.fetched && Date.now() - cache.fetched < DAY_MS) return;
  try {
    const res = await fetch(ONLINE_URL, { cache: "no-store", credentials: "omit", referrerPolicy: "no-referrer" });
    if (!res.ok) return;
    const data = sanitize(await res.json());
    if (!data) return;
    write(CACHE_KEY, { fetched: Date.now(), data });
    table.set(fresher(BUNDLED, data));
  } catch {
    // Offline or blocked: keep what we have and try again next start.
  }
}

/**
 * Newer firmware for the units in `status` (a DeviceStatus snapshot):
 * [{ unit: "rx" | "tx", slot, product, name, installed, latest, date, update }].
 */
export function updatesFor(status, data, hidden = []) {
  if (!status || !data) return [];
  const out = [];
  const add = (unit, slot, product, installed) => {
    const p = product && data.products[product];
    if (!p || !newer(installed, p.version) || hidden.includes(`${product}@${p.version}`)) return;
    out.push({ unit, slot, product, name: p.name, installed, latest: p.version, date: p.date, update: p.update });
  };
  add("rx", null, data.receivers[status.model_id], status.rx?.firmware);
  (status.tx ?? []).forEach((tx, i) => {
    if (tx) add("tx", i, data.transmitters[tx.product_name], tx.firmware);
  });
  return out;
}

// ---- Mic Control itself (desktop) ----

/** "1.10.0" > "1.9.2" */
export function appNewer(latest, current) {
  const a = String(latest).split(".").map(Number);
  const b = String(current).split(".").map(Number);
  if (a.length !== 3 || b.length !== 3 || [...a, ...b].some((n) => !Number.isInteger(n))) return false;
  for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i] > b[i];
  return false;
}

let appChecks = false;

/** A newer Mic Control: { version, current, date, install }, or null. */
export const appUpdate = writable(null);

/**
 * Ask whether there's a newer Mic Control, if allowed and not asked in the last
 * day. Desktop only: the first call turns it on for `setOnline` too.
 */
export async function refreshApp(force = false) {
  appChecks = true;
  if (pref !== "on") return;
  let running = null;
  try {
    running = await getVersion();
  } catch {
    // Not in the app (tests): compare with what the check reported.
  }
  const still = (d) => d && appNewer(d.version, running ?? d.current) ? d : null;
  const cache = read(APP_KEY, null);
  if (!force && cache?.fetched && Date.now() - cache.fetched < DAY_MS) {
    appUpdate.set(still(cache.data));
    return;
  }
  try {
    const data = await appUpdateCheck();
    write(APP_KEY, { fetched: Date.now(), data: data ?? null });
    appUpdate.set(still(data));
  } catch {
    // Offline, or miccontrol.app unreachable: try again next start.
    appUpdate.set(still(cache?.data));
  }
}

/** Latest known version of a product, for the firmware wizard. */
export const latestOf = (data, product) => data?.products?.[product] ?? null;
