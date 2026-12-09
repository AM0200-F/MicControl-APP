import { invoke } from "@tauri-apps/api/core";

/** Fetch a full UI snapshot for the given device id (or the sole device). */
export function snapshot(device) {
  return invoke("snapshot", { device: device ?? null });
}

/** Change one setting on a device. Resolves on success, rejects with a message. */
export function setSetting(device, setting, value) {
  return invoke("set_setting", { device, setting, value });
}

/**
 * Change one setting on a specific transmitter slot (0-based) of a device —
 * for a setting that targets one TX individually rather than mirroring
 * across both (currently just Voice Tone).
 */
export function setTxSetting(device, tx, setting, value) {
  return invoke("set_tx_setting", { device, tx, setting, value });
}

/** Fetch the Linux udev-rules helper text. */
export function udevHelp() {
  return invoke("udev_help");
}

/** The plain-text troubleshooting report (DJI USB devices, frames, commands). */
export function diagnostics() {
  return invoke("diagnostics");
}

/** Open the project's "new issue" page in the browser. */
export function openIssues() {
  return invoke("open_issues");
}

// Firmware for the DJI Mic 2 and DJI Mic (2021): a .bin from dji.com copied
// to the unit's USB drive. Desktop only.

/**
 * Open a product's downloads page on dji.com: "mic-3", "mic-mini",
 * "mobile-rx", "mic-2" or "mic-1". Desktop and mobile.
 */
export function openFirmwarePage(product) {
  return invoke("open_firmware_page", { product });
}

/** Mounted drives: { path, name, dji_transmitter, model, needs_mimo, bins }. */
export function firmwareDrives() {
  return invoke("firmware_drives");
}

/** Ask for the downloaded .bin; resolves to its path or null. */
export function firmwarePickFile() {
  return invoke("firmware_pick_file");
}

/**
 * Copy and check the firmware on a drive. Resolves to { dest, bytes,
 * already_there, other_bins }; rejects with { kind, detail }.
 * Progress arrives as `firmware-progress` events ({ done, total }).
 */
export function firmwareInstall(file, drive) {
  return invoke("firmware_install", { file, drive });
}

/** Show the .bin in Finder / File Explorer, to copy it by hand. */
export function firmwareReveal(file) {
  return invoke("firmware_reveal", { file });
}

/** Safely remove the drive. */
export function firmwareEject(drive) {
  return invoke("firmware_eject", { drive });
}

/**
 * Is there a newer Mic Control? Resolves to { version, current, date, install }
 * or null. Desktop only, and only called with online checks allowed.
 */
export function appUpdateCheck() {
  return invoke("app_update_check");
}

/**
 * Download, check, install and restart. Progress arrives as
 * `app-update-progress` events ({ done, total, installing }).
 */
export function appUpdateInstall() {
  return invoke("app_update_install");
}

/** Open "download" (the latest release) or "changelog" (miccontrol.app). */
export function openAppPage(page) {
  return invoke("open_app_page", { page });
}
