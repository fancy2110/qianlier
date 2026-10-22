/**
 * Single source of truth for the app version in the frontend.
 *
 * `package.json` is kept in lockstep with `src-tauri/tauri.conf.json` and the
 * Cargo workspace version; the Tauri runtime still reports the authoritative
 * value through `getVersion()`.
 */
import pkg from "../../package.json";

export const APP_VERSION: string = pkg.version;
