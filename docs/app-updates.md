# App updates

Since 1.9.0 the desktop app can update itself with
[tauri-plugin-updater](https://v2.tauri.app/plugin/updater/). The code is in
`gui/src-tauri/src/desktop/update.rs` and `gui/src/lib/firmwareCheck.js`.

## How it works

1. The user allows online checks (asked once; also a switch in the diagnostic
   report). The same switch covers the DJI firmware list.
2. At most once a day, the app reads `https://miccontrol.app/app-update.json`.
   That file is a copy of the `latest.json` attached to the newest GitHub
   release; the website's daily workflow (`dji-firmware.yml` in
   qubik89/miccontrol-web) refreshes it.
3. If there's a newer version, a bar offers "Update and restart". Only then
   does the app download the package from GitHub, check its minisign
   signature against the public key in `tauri.conf.json`
   (`plugins.updater.pubkey`), install it and restart.

What each copy does:

| Copy | Package | On "Update" |
| --- | --- | --- |
| macOS .dmg / Homebrew | `DJI-Mic-Control_macOS_arm64.app.tar.gz` | replaces the .app (asks for an admin password if it can't write there) |
| Windows installer | `DJI-Mic-Control_Windows_x64_setup.exe` | runs the installer in passive mode, which restarts the app |
| Linux AppImage | `DJI-Mic-Control_Linux_amd64.AppImage` | replaces the AppImage |
| Windows portable exe, Linux .deb/.rpm, app run from the .dmg | — | opens the download page |

## The signing key

The release workflow signs the three packages with the updater key (the
"Updater packages" step) and the publish job writes `latest.json`. It needs two
repository secrets:

- `TAURI_SIGNING_PRIVATE_KEY`: the private key file's contents.
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: its password.

The key was made with `npx tauri signer generate` and is kept outside the
repository (with a backup in the maintainer's password manager). **If it's
lost, installed copies can't update themselves any more**: a new key means a
new public key in `tauri.conf.json`, and only copies installed after that
release would accept it. Without the secrets (forks) the workflow skips the
packages and the app just offers the download page.

## Testing an update locally (macOS)

Build two copies with a test identifier, so they don't touch the installed
app, and serve the newer one from a local server:

```bash
cd gui
CFG='{"productName":"Mic Control Update Test","identifier":"org.djimic.control.updtest","version":"1.9.0","plugins":{"updater":{"dangerousInsecureTransportProtocol":true}}}'
npx tauri build --bundles app --features update-selftest --config "$CFG"
# copy that .app somewhere, then build again with "version":"1.9.1" (no feature),
# tar the .app as the workflow does, sign it:
npx tauri signer sign -f ~/.tauri/mic-control-updater.key <file>.app.tar.gz
# write a latest.json pointing at http://127.0.0.1:8765/<file>.app.tar.gz, serve it, then:
DJIMIC_UPDATE_URL=http://127.0.0.1:8765/latest.json DJIMIC_UPDATE_SELFTEST=1 \
  "<copy>/Mic Control Update Test.app/Contents/MacOS/djimic-gui"
```

With the `update-selftest` feature and `DJIMIC_UPDATE_SELFTEST=1`, the app
installs the update as soon as it starts. The copy should come back as 1.9.1;
a package whose signature doesn't match is refused ("The signature
verification failed").
