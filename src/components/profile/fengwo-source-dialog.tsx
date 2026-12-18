import { FolderOpenRounded, InsertDriveFileOutlined } from '@mui/icons-material'
import {
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Stack,
  TextField,
  Typography,
} from '@mui/material'
import { open } from '@tauri-apps/plugin-dialog'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import { getFengwoSource, setFengwoSource } from '@/services/cmds'
import { mutate } from '@/services/mutate'
import { showNotice } from '@/services/notice-service'
import { useQuery } from '@/services/query-client'

const sourceKey = ['fengwo-source']

export const FengwoSourceDialog = ({ onClose }: { onClose: () => void }) => {
  const { t } = useTranslation()
  const {
    data,
    isPending,
    mutate: cache,
  } = useQuery({ queryKey: sourceKey, queryFn: getFengwoSource, retry: false })
  const [draft, setDraft] = useState<string | null | undefined>()
  const [saving, setSaving] = useState(false)
  const path = draft === undefined ? data : draft
  const choose = async (directory: boolean) => {
    try {
      const selected = await open({
        directory,
        multiple: false,
        filters: directory
          ? undefined
          : [{ name: 'YAML', extensions: ['yaml', 'yml'] }],
      })
      if (selected) setDraft(selected)
    } catch (err) {
      showNotice.error(err)
    }
  }
  const save = async () => {
    if (draft === undefined) return
    setSaving(true)
    try {
      await mutate(() => setFengwoSource(draft), { id: 'set-fengwo-source' })
      await cache(draft, false)
      onClose()
    } catch {
      // The mutation reports validation errors and leaves the draft editable.
      setSaving(false)
    }
  }
  return (
    <Dialog open maxWidth="sm" fullWidth onClose={saving ? undefined : onClose}>
      <DialogTitle>{t('profiles.snapshot.title')}</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ pt: 0.5 }}>
          <Typography variant="body2" color="text.secondary">
            {t('profiles.snapshot.hint')}
          </Typography>
          <TextField
            multiline
            fullWidth
            label={
              path
                ? t('profiles.snapshot.path')
                : t('profiles.snapshot.default')
            }
            value={path ?? '%APPDATA%\\FengWo\\蜂窝加速器\\profiles'}
            slotProps={{ input: { readOnly: true } }}
          />
          <Stack direction="row" spacing={1}>
            <Button
              variant="outlined"
              disabled={saving}
              startIcon={<FolderOpenRounded />}
              onClick={() => choose(true)}
            >
              {t('profiles.snapshot.folder')}
            </Button>
            <Button
              variant="outlined"
              disabled={saving}
              startIcon={<InsertDriveFileOutlined />}
              onClick={() => choose(false)}
            >
              {t('profiles.snapshot.file')}
            </Button>
          </Stack>
          <Typography variant="caption" color="text.secondary">
            {t('profiles.snapshot.apply')}
          </Typography>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button
          sx={{ mr: 'auto' }}
          disabled={saving || path === null}
          onClick={() => setDraft(null)}
        >
          {t('shared.actions.resetToDefault')}
        </Button>
        <Button disabled={saving} onClick={onClose}>
          {t('shared.actions.cancel')}
        </Button>
        <Button
          variant="contained"
          disabled={
            saving || isPending || draft === undefined || draft === data
          }
          onClick={save}
        >
          {t('shared.actions.save')}
        </Button>
      </DialogActions>
    </Dialog>
  )
}
