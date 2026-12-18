import dayjs from 'dayjs'

import type { DailyProxyTraffic, TrafficBytes } from '@/services/cmds'
import parseTraffic from '@/utils/parse-traffic'

/** Inclusive `YYYY-MM-DD` bounds. */
export interface TrafficRange {
  start: string
  end: string
}

export const DAY_FORMAT = 'YYYY-MM-DD'

export const currentMonthRange = (): TrafficRange => ({
  start: dayjs().startOf('month').format(DAY_FORMAT),
  end: dayjs().endOf('month').format(DAY_FORMAT),
})

export const sumRange = (
  daily: DailyProxyTraffic[],
  range: TrafficRange,
): TrafficBytes =>
  daily.reduce(
    (sum, day) =>
      day.date >= range.start && day.date <= range.end
        ? {
            upload: sum.upload + day.upload,
            download: sum.download + day.download,
          }
        : sum,
    { upload: 0, download: 0 },
  )

export const formatBytes = (bytes: number) => parseTraffic(bytes).join(' ')

export const formatDay = (date: string) => {
  const day = dayjs(date)
  return day.format(day.year() === dayjs().year() ? 'M/D' : 'YYYY/M/D')
}
