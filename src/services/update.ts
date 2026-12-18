import type { Update } from '@tauri-apps/plugin-updater'

// Verge I-168 replaces the official install in place, so an official update would overwrite
// the mod. In-app updates stay disabled until the mod publishes its own signed manifest.
export const APP_UPDATES_DISABLED = true

export const checkForUpdate = async (): Promise<Update | null> => {
  throw new Error('Verge I-168: in-app updates are disabled (应用内更新已禁用)')
}
