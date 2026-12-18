import {
  ClearRounded,
  EditRounded,
  ImageOutlined,
  RestoreRounded,
} from '@mui/icons-material'
import {
  Button,
  IconButton,
  List,
  ListItem,
  ListItemText,
  Slider,
  styled,
  TextField,
  Typography,
  useTheme,
} from '@mui/material'
import { open as openFileDialog } from '@tauri-apps/plugin-dialog'
import { useLockFn } from 'ahooks'
import { useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { BaseDialog, DialogRef } from '@/components/base'
import { EditorViewer } from '@/components/profile/editor-viewer'
import { useVerge } from '@/hooks/use-verge'
import {
  bundledBackground,
  usesBundledBackground,
} from '@/pages/_layout/hooks/theme-background'
import {
  DEFAULT_BACKGROUND_DIM,
  DEFAULT_SURFACE_OPACITY,
} from '@/pages/_layout/hooks/use-custom-theme'
import { defaultDarkTheme, defaultTheme } from '@/pages/_theme'
import { showNotice } from '@/services/notice-service'

import { useSettingDialog } from '../settings-search-context'

const textProps = {
  size: 'small',
  autoComplete: 'off',
  sx: { width: 135 },
} as const

export function ThemeViewer(props: { ref?: React.Ref<DialogRef> }) {
  const { ref } = props
  const { t } = useTranslation()

  const [open, setOpen] = useState(false)
  const [editorOpen, setEditorOpen] = useState(false)
  const [cssEditorValue, setCssEditorValue] = useState('')
  const [cssEditorSavedValue, setCssEditorSavedValue] = useState('')
  const { verge, patchVerge } = useVerge()
  const { theme_setting } = verge ?? {}
  const [theme, setTheme] = useState(theme_setting || {})
  // Latest theme ref to avoid stale closures when saving CSS
  const themeRef = useRef(theme)
  useEffect(() => {
    themeRef.current = theme
  }, [theme])

  useSettingDialog(ref, 'theme-viewer', open, () => ({
    open: () => {
      setOpen(true)
      setTheme({ ...theme_setting })
    },
    close: () => setOpen(false),
  }))

  const handleChange = (field: keyof typeof theme) => (e: any) => {
    setTheme((t) => ({ ...t, [field]: e.target.value }))
  }

  const onSave = useLockFn(async () => {
    try {
      await patchVerge({ theme_setting: theme })
      setOpen(false)
    } catch (err) {
      showNotice.error(err)
    }
  })

  const { palette } = useTheme()

  const dt = palette.mode === 'light' ? defaultTheme : defaultDarkTheme

  type ThemeKey = keyof typeof theme & keyof typeof defaultTheme

  const fieldDefinitions: Array<{ labelKey: string; key: ThemeKey }> = useMemo(
    () => [
      {
        labelKey: 'settings.components.verge.theme.fields.primaryColor',
        key: 'primary_color',
      },
      {
        labelKey: 'settings.components.verge.theme.fields.secondaryColor',
        key: 'secondary_color',
      },
      {
        labelKey: 'settings.components.verge.theme.fields.primaryText',
        key: 'primary_text',
      },
      {
        labelKey: 'settings.components.verge.theme.fields.secondaryText',
        key: 'secondary_text',
      },
      {
        labelKey: 'settings.components.verge.theme.fields.infoColor',
        key: 'info_color',
      },
      {
        labelKey: 'settings.components.verge.theme.fields.warningColor',
        key: 'warning_color',
      },
      {
        labelKey: 'settings.components.verge.theme.fields.errorColor',
        key: 'error_color',
      },
      {
        labelKey: 'settings.components.verge.theme.fields.successColor',
        key: 'success_color',
      },
    ],
    [],
  )

  const openCssEditor = () => {
    const nextCss = themeRef.current?.css_injection ?? ''
    setCssEditorValue(nextCss)
    setCssEditorSavedValue(nextCss)
    setEditorOpen(true)
  }

  const chooseBackground = useLockFn(async () => {
    const selected = await openFileDialog({
      multiple: false,
      directory: false,
      filters: [
        {
          name: t('settings.components.verge.theme.fields.backgroundImage'),
          extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp'],
        },
      ],
    })
    if (typeof selected === 'string') {
      setTheme((t) => ({ ...t, background_image: selected }))
    }
  })

  const isDefault = usesBundledBackground(theme.background_image)
  const backgroundName = isDefault
    ? t('settings.components.verge.theme.fields.bundledImage')
    : theme.background_image?.split(/[\\/]/).pop()

  const renderSlider = (
    labelKey: string,
    key: 'background_dim' | 'surface_opacity',
    fallback: number,
    min: number,
    max: number,
  ) => (
    <Item key={key} data-setting-target={labelKey}>
      <ListItemText primary={t(labelKey)} />
      <Slider
        size="small"
        value={theme[key] ?? fallback}
        min={min}
        max={max}
        step={0.05}
        valueLabelDisplay="auto"
        valueLabelFormat={(value) => `${Math.round(value * 100)}%`}
        onChange={(_, value) =>
          setTheme((t) => ({ ...t, [key]: value as number }))
        }
        sx={{ width: 135, mr: 1 }}
      />
    </Item>
  )

  const handleSaveCss = useLockFn(async () => {
    const prevTheme = themeRef.current || {}
    setTheme({ ...prevTheme, css_injection: cssEditorValue })
    setCssEditorSavedValue(cssEditorValue)
  })

  const renderItem = (labelKey: string, key: ThemeKey) => {
    const label = t(labelKey)
    return (
      <Item key={key} data-setting-target={labelKey}>
        <ListItemText primary={label} />
        <Round sx={{ background: theme[key] || dt[key] }} />
        <TextField
          {...textProps}
          value={theme[key] ?? ''}
          placeholder={dt[key]}
          onChange={handleChange(key)}
          onKeyDown={(e) => e.key === 'Enter' && onSave()}
        />
      </Item>
    )
  }

  return (
    <BaseDialog
      open={open}
      title={t('settings.components.verge.theme.title')}
      okBtn={t('shared.actions.save')}
      cancelBtn={t('shared.actions.cancel')}
      contentSx={{ width: 400, maxHeight: 505, overflow: 'auto', pb: 0 }}
      onClose={() => setOpen(false)}
      onCancel={() => setOpen(false)}
      onOk={onSave}
    >
      <span data-settings-dialog="theme-viewer" />
      <List sx={{ pt: 0 }}>
        {fieldDefinitions.map((field) => renderItem(field.labelKey, field.key))}

        <Item data-setting-target="settings.components.verge.theme.fields.fontFamily">
          <ListItemText
            primary={t('settings.components.verge.theme.fields.fontFamily')}
          />
          <TextField
            {...textProps}
            value={theme.font_family ?? ''}
            onChange={handleChange('font_family')}
            onKeyDown={(e) => e.key === 'Enter' && onSave()}
          />
        </Item>
        <Item data-setting-target="settings.components.verge.theme.fields.backgroundImage">
          <ListItemText
            primary={t(
              'settings.components.verge.theme.fields.backgroundImage',
            )}
            secondary={
              backgroundName ? (
                <Typography
                  component="span"
                  variant="caption"
                  title={
                    isDefault
                      ? backgroundName
                      : (theme.background_image ?? undefined)
                  }
                  noWrap
                  sx={{ display: 'block', maxWidth: 150 }}
                >
                  {backgroundName}
                </Typography>
              ) : undefined
            }
          />
          {bundledBackground && !isDefault && (
            <IconButton
              size="small"
              aria-label={t(
                'settings.components.verge.theme.actions.restoreImage',
              )}
              title={t('settings.components.verge.theme.actions.restoreImage')}
              onClick={() =>
                setTheme((t) => ({ ...t, background_image: null }))
              }
            >
              <RestoreRounded fontSize="small" />
            </IconButton>
          )}
          {backgroundName && (
            <IconButton
              size="small"
              aria-label={t(
                'settings.components.verge.theme.actions.clearImage',
              )}
              title={t('settings.components.verge.theme.actions.clearImage')}
              onClick={() => setTheme((t) => ({ ...t, background_image: '' }))}
            >
              <ClearRounded fontSize="small" />
            </IconButton>
          )}
          <Button
            startIcon={<ImageOutlined />}
            variant="outlined"
            onClick={chooseBackground}
          >
            {t('settings.components.verge.theme.actions.chooseImage')}
          </Button>
        </Item>
        {backgroundName &&
          renderSlider(
            'settings.components.verge.theme.fields.backgroundDim',
            'background_dim',
            DEFAULT_BACKGROUND_DIM,
            0,
            0.8,
          )}
        {backgroundName &&
          renderSlider(
            'settings.components.verge.theme.fields.surfaceOpacity',
            'surface_opacity',
            DEFAULT_SURFACE_OPACITY,
            0.2,
            1,
          )}
        <Item data-setting-target="settings.components.verge.theme.fields.cssInjection">
          <ListItemText
            primary={t('settings.components.verge.theme.fields.cssInjection')}
          />
          <Button
            data-setting-target="settings.components.verge.theme.actions.editCss"
            startIcon={<EditRounded />}
            variant="outlined"
            onClick={openCssEditor}
          >
            {t('settings.components.verge.theme.actions.editCss')}
          </Button>
          {editorOpen && (
            <EditorViewer
              open={true}
              title={t('settings.components.verge.theme.dialogs.editCssTitle')}
              value={cssEditorValue}
              language="css"
              path="theme-css.css"
              dirty={cssEditorValue !== cssEditorSavedValue}
              onChange={setCssEditorValue}
              onSave={handleSaveCss}
              onClose={() => {
                setEditorOpen(false)
              }}
            />
          )}
        </Item>
      </List>
    </BaseDialog>
  )
}

const Item = styled(ListItem)(() => ({
  padding: '5px 2px',
}))

const Round = styled('div')(() => ({
  width: '24px',
  height: '24px',
  borderRadius: '18px',
  display: 'inline-block',
  marginRight: '8px',
}))
