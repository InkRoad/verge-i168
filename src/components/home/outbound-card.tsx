import {
  CableRounded,
  DeviceHubRounded,
  InfoOutlined,
  RefreshRounded,
  RouteRounded,
  WifiRounded,
} from '@mui/icons-material'
import {
  Box,
  IconButton,
  MenuItem,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import { useVerge } from '@/hooks/use-verge'
import { getOutboundAdapters } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { useQuery } from '@/services/query-client'

import { EnhancedCard } from './enhanced-card'

type Field = 'proxy_interface' | 'direct_interface'

export const OutboundCard = () => {
  const { t } = useTranslation()
  const { verge, patchVerge } = useVerge()
  const [saving, setSaving] = useState(false)
  const { data, error, refetch, isFetching } = useQuery({
    queryKey: ['getOutboundAdapters'],
    queryFn: getOutboundAdapters,
    refetchInterval: 5000,
  })
  const adapters = data?.adapters ?? []
  const change = useLockFn(async (field: Field, id: string) => {
    const adapter = adapters.find((a) => a.id === id)
    if (id && !adapter?.connected) return
    setSaving(true)
    try {
      await patchVerge({ [field]: { id, name: adapter?.name ?? '' } })
    } catch (err) {
      showNotice.error(err)
    } finally {
      setSaving(false)
    }
  })

  const selector = (field: Field, label: string) => {
    const saved = verge?.[field]
    const name =
      saved?.name ?? (field === 'proxy_interface' ? data?.inherited_proxy : '')
    const current = adapters.find((a) =>
      saved ? a.id === saved.id : a.name === name,
    )
    const missing = !!name && !current
    const offline = missing || current?.connected === false
    const Icon = current
      ? current.wireless
        ? WifiRounded
        : CableRounded
      : RouteRounded
    const status = error
      ? t('home.components.outbound.error')
      : offline
        ? t('home.components.outbound.down')
        : current
          ? [
              t('home.components.outbound.up'),
              current.mbps ? `${current.mbps} Mbps` : '',
            ]
              .filter(Boolean)
              .join(' · ')
          : t('home.components.outbound.system')
    return (
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <TextField
          select
          fullWidth
          size="small"
          label={label}
          error={offline || !!error}
          disabled={!data || !verge || saving || !!error}
          value={missing ? 'missing' : (current?.id ?? '')}
          onChange={(event) => void change(field, event.target.value)}
          slotProps={{
            inputLabel: { shrink: true },
            input: {
              startAdornment: (
                <Icon
                  sx={{
                    fontSize: 18,
                    mr: 1,
                    color: offline ? 'error.main' : 'primary.main',
                  }}
                />
              ),
            },
            select: { displayEmpty: true },
          }}
        >
          <MenuItem value="">{t('home.components.outbound.auto')}</MenuItem>
          {missing && (
            <MenuItem value="missing" disabled>
              {name}
            </MenuItem>
          )}
          {adapters.map((a) => (
            <MenuItem
              key={a.id}
              value={a.id}
              disabled={!a.connected}
              title={a.description}
            >
              {a.name}
            </MenuItem>
          ))}
        </TextField>
        <Stack
          direction="row"
          spacing={0.75}
          sx={{ mt: 1, alignItems: 'center' }}
          title={current?.description}
        >
          <Box
            sx={{
              width: 7,
              height: 7,
              flexShrink: 0,
              borderRadius: '50%',
              bgcolor:
                error || offline
                  ? 'error.main'
                  : current
                    ? 'success.main'
                    : 'text.disabled',
            }}
          />
          <Typography variant="caption" color="text.secondary" noWrap>
            {data || error ? status : '…'}
          </Typography>
        </Stack>
      </Box>
    )
  }
  return (
    <EnhancedCard
      title={t('home.components.outbound.title')}
      icon={<DeviceHubRounded />}
      action={
        <Stack direction="row" sx={{ alignItems: 'center' }} spacing={0.5}>
          <Tooltip arrow title={t('home.components.outbound.hint')}>
            <InfoOutlined
              tabIndex={0}
              sx={{ fontSize: 18, color: 'text.secondary' }}
            />
          </Tooltip>
          <Tooltip arrow title={t('home.components.outbound.refresh')}>
            <IconButton
              size="small"
              aria-label={t('home.components.outbound.refresh')}
              onClick={() => void refetch()}
              disabled={isFetching}
            >
              <RefreshRounded fontSize="small" />
            </IconButton>
          </Tooltip>
        </Stack>
      }
    >
      <Stack direction="row" spacing={2} sx={{ my: 'auto', pt: 0.5 }}>
        {selector('proxy_interface', t('home.components.outbound.proxy'))}
        {selector('direct_interface', t('home.components.outbound.direct'))}
      </Stack>
    </EnhancedCard>
  )
}
