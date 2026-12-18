import type { Update } from '@tauri-apps/plugin-updater'

// Keep updates disabled until Verge I-168 publishes its own signed manifest.
export const APP_UPDATES_DISABLED = true

export const checkForUpdate = async (): Promise<Update | null> => {
  throw new Error('Verge I-168: in-app updates are disabled (应用内更新已禁用)')
}
