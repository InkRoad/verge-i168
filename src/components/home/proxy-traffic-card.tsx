import {
  CalendarMonthRounded,
  DataUsageRounded,
  RestartAltRounded,
} from '@mui/icons-material'
import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogContentText,
  DialogTitle,
  IconButton,
  Stack,
  Tooltip,
  Typography,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import {
  type TrafficBytes,
  getProxyTraffic,
  getProxyTrafficDaily,
  resetProxyTraffic,
} from '@/services/cmds'
import { mutate } from '@/services/mutate'
import { useQuery } from '@/services/query-client'

import { EnhancedCard } from './enhanced-card'
import { ProxyTrafficCalendar } from './proxy-traffic-calendar'
import { currentMonthRange, formatBytes, sumRange } from './proxy-traffic-range'

const PROXY_TRAFFIC_KEY = ['getProxyTraffic']
const PROXY_TRAFFIC_DAILY_KEY = ['getProxyTrafficDaily']
const REFRESH_INTERVAL_MS = 3000

const PeriodStat = ({
  label,
  bytes,
}: {
  label: string
  bytes: TrafficBytes
}) => (
  <Box sx={{ flex: 1, minWidth: 0 }}>
    <Typography variant="body2" color="text.secondary" noWrap>
      {label}
    </Typography>
    <Typography variant="h6" noWrap>
      {formatBytes(bytes.upload + bytes.download)}
    </Typography>
    <Typography variant="caption" color="text.secondary" noWrap>
      ↑ {formatBytes(bytes.upload)} · ↓ {formatBytes(bytes.download)}
    </Typography>
  </Box>
)

export const ProxyTrafficCard = () => {
  const { t } = useTranslation()
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [calendarOpen, setCalendarOpen] = useState(false)
  const { data } = useQuery({
    queryKey: PROXY_TRAFFIC_KEY,
    queryFn: getProxyTraffic,
    refetchInterval: REFRESH_INTERVAL_MS,
  })
  const { data: daily } = useQuery({
    queryKey: PROXY_TRAFFIC_DAILY_KEY,
    queryFn: getProxyTrafficDaily,
    refetchInterval: REFRESH_INTERVAL_MS,
  })

  const monthBytes = sumRange(daily ?? [], currentMonthRange())

  const onReset = useLockFn(async () => {
    setConfirmOpen(false)
    // mutate already reports the failure.
    await mutate(() => resetProxyTraffic(), {
      id: 'reset-proxy-traffic',
      revalidate: [PROXY_TRAFFIC_KEY, PROXY_TRAFFIC_DAILY_KEY],
    }).catch(() => {})
  })

  // The backend refuses a reset when the saved totals could not be loaded.
  const canReset = data?.persisted === true

  return (
    <EnhancedCard
      title={t('home.page.cards.proxyTraffic')}
      icon={<DataUsageRounded />}
      iconColor="error"
      action={
        <Stack direction="row" spacing={0.5}>
          <Tooltip title={t('home.components.proxyTraffic.calendar')} arrow>
            <IconButton size="small" onClick={() => setCalendarOpen(true)}>
              <CalendarMonthRounded fontSize="small" />
            </IconButton>
          </Tooltip>
          {canReset && (
            <Tooltip title={t('home.components.proxyTraffic.reset')} arrow>
              <IconButton size="small" onClick={() => setConfirmOpen(true)}>
                <RestartAltRounded fontSize="small" />
              </IconButton>
            </Tooltip>
          )}
        </Stack>
      }
    >
      <Stack direction="row" spacing={2}>
        <PeriodStat
          label={t('home.components.proxyTraffic.today')}
          bytes={data?.today ?? { upload: 0, download: 0 }}
        />
        <PeriodStat
          label={t('home.components.proxyTraffic.month')}
          bytes={monthBytes}
        />
        <PeriodStat
          label={t('home.components.proxyTraffic.total')}
          bytes={data?.total ?? { upload: 0, download: 0 }}
        />
      </Stack>
      {data?.persisted === false && (
        <Alert severity="warning" sx={{ mt: 1.5, py: 0 }}>
          {t('home.components.proxyTraffic.unavailable')}
        </Alert>
      )}

      {calendarOpen && (
        <ProxyTrafficCalendar
          daily={daily ?? []}
          onClose={() => setCalendarOpen(false)}
        />
      )}
      <Dialog
        open={confirmOpen && canReset}
        onClose={() => setConfirmOpen(false)}
      >
        <DialogTitle>
          {t('home.components.proxyTraffic.resetTitle')}
        </DialogTitle>
        <DialogContent>
          <DialogContentText>
            {t('home.components.proxyTraffic.resetMessage')}
          </DialogContentText>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setConfirmOpen(false)}>
            {t('shared.actions.cancel')}
          </Button>
          <Button color="error" onClick={onReset}>
            {t('home.components.proxyTraffic.reset')}
          </Button>
        </DialogActions>
      </Dialog>
    </EnhancedCard>
  )
}
