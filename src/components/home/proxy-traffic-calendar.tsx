import { ChevronLeftRounded, ChevronRightRounded } from '@mui/icons-material'
import {
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  IconButton,
  Stack,
  Typography,
  alpha,
} from '@mui/material'
import dayjs from 'dayjs'
import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'

import type { DailyProxyTraffic } from '@/services/cmds'

import {
  DAY_FORMAT,
  type TrafficRange,
  formatBytes,
  formatDay,
  sumRange,
} from './proxy-traffic-range'

interface Draft {
  start: string
  end: string | null
}

/** Looks up the traffic between two days; changes nothing. */
export const ProxyTrafficCalendar = ({
  daily,
  onClose,
}: {
  daily: DailyProxyTraffic[]
  onClose: () => void
}) => {
  const { t } = useTranslation()
  const [month, setMonth] = useState(() => dayjs().startOf('month'))
  const [draft, setDraft] = useState<Draft | null>(null)

  const totals = useMemo(
    () => new Map(daily.map((day) => [day.date, day.upload + day.download])),
    [daily],
  )

  // Weeks start on Monday.
  const firstCell = month.subtract((month.day() + 6) % 7, 'day')
  const weeks = Math.ceil(
    (month.diff(firstCell, 'day') + month.daysInMonth()) / 7,
  )
  const cells = Array.from({ length: weeks * 7 }, (_, index) =>
    firstCell.add(index, 'day'),
  )
  const today = dayjs().format(DAY_FORMAT)

  // A range spans at least two days, so the end must come after the start.
  const pick = (date: string) =>
    setDraft(
      draft && draft.end === null && date > draft.start
        ? { start: draft.start, end: date }
        : { start: date, end: null },
    )

  const complete: TrafficRange | null =
    draft?.end != null ? { start: draft.start, end: draft.end } : null
  const completeTotal = complete ? sumRange(daily, complete) : null

  return (
    <Dialog open onClose={onClose} maxWidth="sm" fullWidth>
      <DialogTitle>{t('home.components.proxyTraffic.calendar')}</DialogTitle>
      <DialogContent>
        <Stack
          direction="row"
          spacing={1}
          sx={{ mb: 1, alignItems: 'center', justifyContent: 'center' }}
        >
          <IconButton
            size="small"
            aria-label={t('shared.actions.previous')}
            onClick={() => setMonth(month.subtract(1, 'month'))}
          >
            <ChevronLeftRounded />
          </IconButton>
          <Typography variant="subtitle1" sx={{ minWidth: 96 }} align="center">
            {month.format('YYYY-MM')}
          </Typography>
          <IconButton
            size="small"
            aria-label={t('shared.actions.next')}
            onClick={() => setMonth(month.add(1, 'month'))}
          >
            <ChevronRightRounded />
          </IconButton>
        </Stack>
        <Box
          sx={{
            display: 'grid',
            gridTemplateColumns: 'repeat(7, 1fr)',
            gap: 0.5,
          }}
        >
          {Array.from({ length: 7 }, (_, index) => (
            <Typography
              key={index}
              variant="caption"
              color="text.secondary"
              align="center"
            >
              {dayjs()
                .day((index + 1) % 7)
                .format('dd')}
            </Typography>
          ))}
          {cells.map((cell) => {
            const date = cell.format(DAY_FORMAT)
            const bytes = totals.get(date)
            const endpoint = date === draft?.start || date === draft?.end
            const inRange =
              complete !== null && date > complete.start && date < complete.end
            return (
              <Box
                key={date}
                component="button"
                type="button"
                onClick={() => pick(date)}
                sx={(theme) => ({
                  border: 'none',
                  borderRadius: 1,
                  py: 0.75,
                  cursor: 'pointer',
                  font: 'inherit',
                  color: endpoint ? 'primary.contrastText' : 'text.primary',
                  bgcolor: endpoint
                    ? 'primary.main'
                    : inRange
                      ? alpha(theme.palette.primary.main, 0.15)
                      : 'transparent',
                  opacity: cell.isSame(month, 'month') ? 1 : 0.35,
                  outline:
                    date === today
                      ? `1px solid ${theme.palette.primary.main}`
                      : 'none',
                  '&:hover': endpoint
                    ? undefined
                    : { bgcolor: alpha(theme.palette.primary.main, 0.08) },
                  '&:focus-visible': {
                    outline: `2px solid ${theme.palette.primary.main}`,
                  },
                })}
              >
                <Typography variant="body2" component="div">
                  {cell.date()}
                </Typography>
                <Typography
                  variant="caption"
                  component="div"
                  noWrap
                  sx={{ fontSize: 10.5, opacity: bytes ? 0.85 : 0 }}
                >
                  {bytes ? formatBytes(bytes) : '-'}
                </Typography>
              </Box>
            )
          })}
        </Box>
      </DialogContent>
      <DialogActions sx={{ px: 3 }}>
        <Typography variant="body2" color="text.secondary" sx={{ mr: 'auto' }}>
          {complete && completeTotal
            ? t('home.components.proxyTraffic.rangeTotal', {
                start: formatDay(complete.start),
                end: formatDay(complete.end),
                total: formatBytes(
                  completeTotal.upload + completeTotal.download,
                ),
              })
            : t(
                draft
                  ? 'home.components.proxyTraffic.pickEnd'
                  : 'home.components.proxyTraffic.pickStart',
              )}
        </Typography>
        <Button onClick={onClose}>{t('shared.actions.close')}</Button>
      </DialogActions>
    </Dialog>
  )
}
