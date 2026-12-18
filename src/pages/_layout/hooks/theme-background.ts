import { convertFileSrc } from '@tauri-apps/api/core'

// The optional local artwork is emitted into frontendDist and embedded by Tauri.
const images = import.meta.glob<string>('/assets/image/bg-festival.jpg', {
  eager: true,
  query: '?url',
  import: 'default',
})
export const bundledBackground = Object.values(images)[0]

export function usesBundledBackground(source?: string | null) {
  // Recognize the previous installation's local copy, without overriding other custom images.
  return (
    !!bundledBackground &&
    (source == null ||
      source
        .replaceAll('\\', '/')
        .toLowerCase()
        .endsWith(
          '/io.github.clash-verge-rev.clash-verge-rev/backgrounds/bg-festival.jpg',
        ))
  )
}

export function backgroundUrl(source?: string | null) {
  if (usesBundledBackground(source)) return bundledBackground
  if (!source) return ''
  return /^(https?|data):/i.test(source) ? source : convertFileSrc(source)
}
