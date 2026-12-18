// Browser-only preview backend for `pnpm web:dev`. The guard below is false in
// every production build and inside the Tauri webview, so none of this ships.
import type { Channel, InvokeArgs } from '@tauri-apps/api/core'
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks'

type Args = Record<string, unknown>

// Everything lives inside this function so production builds drop it whole.
function installBrowserMock() {
  const NODES = ['HK 01', 'JP 01', 'SG 01', 'US 01']
  const NOW = Date.now()
  // Set in an untracked .env.development.local, so no artwork lands in the repository.
  const PREVIEW_BACKGROUND: string | undefined =
    import.meta.env.VITE_PREVIEW_BACKGROUND || undefined

  const capabilities = {
    udp: true,
    xudp: false,
    tfo: false,
    mptcp: false,
    smux: false,
  }

  const history = (delay: number) => [
    { time: new Date(NOW).toISOString(), delay },
  ]

  const delayOf = (name: string) => 60 + ((name.charCodeAt(0) * 37) % 240)

  const mihomoProxy = (name: string, type: string, extra: Args = {}) => ({
    name,
    type,
    alive: true,
    history: history(type === 'Direct' ? 0 : delayOf(name)),
    extra: {},
    udp: true,
    uot: false,
    xudp: false,
    tfo: false,
    mptcp: false,
    smux: false,
    interface: '',
    dialerProxy: '',
    routingMark: 0,
    providerName: 'default',
    ...extra,
  })

  const proxies = () => {
    const entries = [
      mihomoProxy('DIRECT', 'Direct'),
      mihomoProxy('REJECT', 'Reject'),
      ...NODES.map((name) => mihomoProxy(name, 'Shadowsocks')),
      mihomoProxy('Auto', 'URLTest', { all: NODES, now: 'HK 01' }),
      mihomoProxy('Proxy', 'Selector', {
        all: ['Auto', ...NODES, 'DIRECT'],
        now: state.selected,
      }),
      mihomoProxy('GLOBAL', 'Selector', {
        all: ['Proxy', 'Auto', ...NODES, 'DIRECT', 'REJECT'],
        now: 'Proxy',
      }),
    ]
    return { proxies: Object.fromEntries(entries.map((p) => [p.name, p])) }
  }

  const nodeRef = (name: string) => ({ kind: 'node', name, recordId: name })
  const groupRef = (name: string) => ({ kind: 'group', name })
  const memberRef = (name: string) =>
    ['Auto', 'Proxy'].includes(name) ? groupRef(name) : nodeRef(name)

  const groupView = (
    name: string,
    type: string,
    members: string[],
    now: string,
  ) => ({
    name,
    type,
    now,
    history: [],
    members: members.map(memberRef),
    ...capabilities,
  })

  const proxyView = () => ({
    schemaVersion: 1,
    orderSource: 'runtime',
    providerState: 'ready',
    global: groupView(
      'GLOBAL',
      'Selector',
      ['Proxy', 'Auto', ...NODES, 'DIRECT', 'REJECT'],
      'Proxy',
    ),
    direct: 'DIRECT',
    groups: [
      groupView(
        'Proxy',
        'Selector',
        ['Auto', ...NODES, 'DIRECT'],
        state.selected,
      ),
      groupView('Auto', 'URLTest', NODES, 'HK 01'),
    ],
    records: Object.fromEntries(
      [...NODES, 'DIRECT', 'REJECT'].map((name) => [
        name,
        {
          recordId: name,
          name,
          type: NODES.includes(name)
            ? 'Shadowsocks'
            : name === 'DIRECT'
              ? 'Direct'
              : 'Reject',
          history: history(NODES.includes(name) ? delayOf(name) : 0),
          source: { kind: 'core', proxyName: name },
          ...capabilities,
        },
      ]),
    ),
    standalone: [],
    providers: [],
  })

  const HOSTS = [
    ['www.google.com', 'Proxy', 'DOMAIN-SUFFIX'],
    ['api.github.com', 'Proxy', 'DOMAIN-SUFFIX'],
    ['www.baidu.com', 'DIRECT', 'GEOSITE'],
    ['mirrors.aliyun.com', 'DIRECT', 'GEOSITE'],
    ['www.youtube.com', 'Proxy', 'GEOSITE'],
  ] as const

  const connections = (tick: number) => ({
    downloadTotal: state.downTotal,
    uploadTotal: state.upTotal,
    memory: 48 * 1024 * 1024,
    connections: HOSTS.map(([host, policy, rule], i) => ({
      id: `mock-${i}`,
      metadata: {
        network: 'tcp',
        type: 'HTTP',
        sourceIP: '127.0.0.1',
        destinationIP: '',
        sourceGeoIP: null,
        destinationGeoIP: null,
        sourceIPASN: '',
        destinationIPASN: '',
        sourcePort: String(52000 + i),
        destinationPort: '443',
        inboundIP: '127.0.0.1',
        inboundPort: '7897',
        inboundName: 'DEFAULT-MIXED',
        inboundUser: '',
        host,
        dnsMode: 'normal',
        uid: 0,
        process: i % 2 ? 'chrome.exe' : 'msedge.exe',
        processPath: '',
        specialProxy: '',
        specialRules: '',
        remoteDestination: '',
        dscp: 0,
        sniffHost: '',
      },
      upload: (tick + 1) * (i + 1) * 2048,
      download: (tick + 1) * (i + 1) * 16384,
      start: new Date(NOW - i * 60_000).toISOString(),
      chains: policy === 'DIRECT' ? ['DIRECT'] : [state.selected, 'Proxy'],
      providerChains: null,
      rule,
      rulePayload: host.split('.').slice(-2).join('.'),
    })),
  })

  const RULES = HOSTS.map(([host, policy, rule], index) => ({
    type: rule === 'GEOSITE' ? 'GeoSite' : 'DomainSuffix',
    index,
    payload: host.split('.').slice(-2).join('.'),
    proxy: policy,
    size: -1,
  }))

  const state = {
    selected: 'HK 01',
    mode: 'rule',
    upTotal: 0,
    downTotal: 0,
    trafficReset: false,
    verge: {
      language: 'zh',
      theme_mode: 'system',
      traffic_graph: true,
      enable_memory_usage: true,
      enable_system_proxy: false,
      enable_tun_mode: false,
      enable_auto_launch: false,
      enable_silent_start: false,
      auto_check_update: true,
      proxy_layout_column: 6,
      app_log_level: 'warn',
      theme_setting: null,
    } as Args,
  }

  const streams = new Map<number, number>()
  let nextStreamId = 1

  const openStream = (
    channel: Channel<unknown>,
    frame: (tick: number) => unknown,
  ) => {
    const id = nextStreamId++
    let tick = 0
    streams.set(
      id,
      window.setInterval(() => {
        channel.onmessage(frame(tick++))
      }, 1000),
    )
    return id
  }

  const trafficFrame = () => {
    const up = Math.round(20_000 + Math.random() * 80_000)
    const down = Math.round(200_000 + Math.random() * 1_800_000)
    state.upTotal += up
    state.downTotal += down
    return { up, down, upTotal: state.upTotal, downTotal: state.downTotal }
  }

  const MOCK_HISTORY_DAYS = 40
  const localDate = (date: Date) =>
    `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`
  const mockTrafficToday = () => ({
    upload: Math.round(state.upTotal / 10),
    download: Math.round(state.downTotal / 3),
  })
  const mockTrafficDaily = () => {
    const days = []
    if (!state.trafficReset) {
      for (let back = MOCK_HISTORY_DAYS; back >= 1; back--) {
        const date = new Date(NOW - back * 86400_000)
        // Some idle days, the rest between 0.2 and 3.4 GB.
        if (back % 9 === 5) continue
        const download = (((back * 37) % 17) + 1) * 200 * 1024 ** 2
        days.push({
          date: localDate(date),
          upload: Math.round(download / 14),
          download,
        })
      }
    }
    const today = mockTrafficToday()
    if (today.upload + today.download > 0) {
      days.push({ date: localDate(new Date()), ...today })
    }
    return days
  }

  const LOG_LINES = HOSTS.map(
    ([host, policy]) =>
      `[TCP] 127.0.0.1:52000 --> ${host}:443 match DomainSuffix using ${policy}`,
  )

  const profiles = {
    current: 'mock-remote',
    items: [
      {
        uid: 'mock-local',
        type: 'local',
        name: '蜂窝加速器（本地订阅）',
        file: 'mock-local.yaml',
        updated: Math.floor(NOW / 1000),
      },
      {
        uid: 'mock-remote',
        type: 'remote',
        name: 'Demo Subscription',
        file: 'mock-remote.yaml',
        url: 'https://example.com/subscription',
        updated: Math.floor(NOW / 1000) - 3600,
        extra: {
          upload: 2 * 1024 ** 3,
          download: 18 * 1024 ** 3,
          total: 200 * 1024 ** 3,
          expire: Math.floor(NOW / 1000) + 30 * 86400,
        },
        option: {
          merge: null,
          script: null,
          rules: null,
          proxies: null,
          groups: null,
        },
      },
    ],
  }

  let snapshotSource: string | null = null
  let maximized = false
  const handlers: Record<string, (args: Args) => unknown> = {
    get_verge_config: () => state.verge,
    patch_verge_config: ({ payload }) => {
      Object.assign(state.verge, payload)
      return null
    },
    get_clash_info: () => ({
      mixed_port: 7897,
      socks_port: 0,
      port: 0,
      server: '127.0.0.1:9097',
      secret: null,
    }),
    get_clash_mode: () => state.mode,
    patch_clash_mode: ({ payload }) => {
      state.mode = String(payload)
      return null
    },
    get_runtime_config: () => ({ mode: state.mode, 'mixed-port': 7897 }),
    get_runtime_state: () => ({
      mode: 'Service',
      service: 'ready',
      serviceUnavailableReason: null,
      pendingAction: null,
      sidecarAllowed: true,
      isAdmin: false,
      opInFlight: false,
      serviceUsable: true,
      tunCapable: true,
      serviceNeedsAttention: false,
    }),
    get_pending_failures: () => [],
    get_sidecar_failure: () => ({ revision: 0, detail: null }),
    get_core_startup_error: () => null,
    get_system_info: () => ({
      system_name: 'Windows',
      system_version: '11 (browser preview)',
    }),
    get_app_uptime: () => Date.now() - NOW,
    get_sys_proxy: () => ({
      enable: false,
      server: '127.0.0.1:7897',
      bypass: '',
    }),
    get_auto_proxy: () => ({ enable: false, url: '' }),
    get_network_interfaces: () => ['Wi-Fi', 'Ethernet'],
    get_outbound_adapters: () => ({
      inherited_proxy: 'WLAN',
      adapters: [
        {
          id: 'wifi',
          name: 'WLAN',
          description: 'Intel Wi-Fi 6 AX201',
          connected: true,
          wireless: true,
          mbps: 433,
        },
        {
          id: 'lan',
          name: '以太网',
          description: 'Realtek PCIe GbE',
          connected: true,
          wireless: false,
          mbps: 100,
        },
      ],
    }),
    get_system_hostname: () => 'preview',
    get_proxy_view: proxyView,
    get_profiles: () => profiles,
    sync_fengwo_snapshot: () => false,
    get_fengwo_source: () => snapshotSource,
    set_fengwo_source: ({ path }) => {
      snapshotSource = path as string | null
      return null
    },
    'plugin:dialog|open': ({ options }) => {
      const { directory, filters } = options as {
        directory?: boolean
        filters?: { extensions: string[] }[]
      }
      if (directory) return 'D:\\Demo\\profiles'
      // Without an asset protocol the preview can only show a background served over HTTP.
      if (filters?.some((filter) => filter.extensions.includes('png'))) {
        return PREVIEW_BACKGROUND ?? null
      }
      return 'D:\\Demo\\profiles\\snapshot.yaml'
    },
    get_next_update_time: () => null,
    get_clash_logs: () => LOG_LINES,
    get_runtime_logs: () => ({}),
    get_unlock_items: () => [],
    list_local_backup: () => [],
    list_webdav_backup: () => [],
    test_delay: () => 120,
    get_proxy_traffic: () => {
      const today = mockTrafficToday()
      const total = mockTrafficDaily().reduce(
        (sum, day) => ({
          upload: sum.upload + day.upload,
          download: sum.download + day.download,
        }),
        { upload: 0, download: 0 },
      )
      return { today, total, persisted: true }
    },
    get_proxy_traffic_daily: () => mockTrafficDaily(),
    reset_proxy_traffic: () => {
      state.trafficReset = true
      state.upTotal = 0
      state.downTotal = 0
      return null
    },
    'plugin:app|version': () => '1.0.0',
    'plugin:app|name': () => 'Verge I-168',
    'plugin:window|is_visible': () => true,
    'plugin:window|is_decorated': () => false,
    'plugin:window|is_maximized': () => maximized,
    'plugin:window|maximize': () => {
      maximized = true
    },
    'plugin:window|unmaximize': () => {
      maximized = false
    },
    'plugin:mihomo|get_version': () => ({ meta: true, version: 'v1.19.35' }),
    'plugin:mihomo|get_proxies': proxies,
    'plugin:mihomo|get_connections': () => connections(0),
    'plugin:mihomo|get_rules': () => ({ rules: RULES }),
    'plugin:mihomo|get_proxy_providers': () => ({ providers: {} }),
    'plugin:mihomo|get_rule_providers': () => ({ providers: {} }),
    'plugin:mihomo|get_base_config': () => ({
      port: 0,
      socksPort: 0,
      redirPort: 0,
      tproxyPort: 0,
      mixedPort: 7897,
      allowLan: false,
      mode: state.mode,
      logLevel: 'warning',
      ipv6: false,
    }),
    'plugin:mihomo|select_node_for_group': ({ groupName, node }) => {
      if (groupName === 'Proxy') state.selected = String(node)
      return null
    },
    'plugin:mihomo|delay_proxy_by_name': ({ proxyName }) => ({
      delay: delayOf(String(proxyName)),
    }),
    'plugin:mihomo|delay_group': () =>
      Object.fromEntries(NODES.map((name) => [name, delayOf(name)])),
    'plugin:mihomo|ws_traffic': ({ onMessage }) =>
      openStream(onMessage as Channel<unknown>, trafficFrame),
    'plugin:mihomo|ws_memory': ({ onMessage }) =>
      openStream(onMessage as Channel<unknown>, (tick) => ({
        inuse: (40 + (tick % 10)) * 1024 * 1024,
        oslimit: 0,
      })),
    'plugin:mihomo|ws_connections': ({ onMessage }) =>
      openStream(onMessage as Channel<unknown>, connections),
    'plugin:mihomo|ws_connections_count': ({ onMessage }) =>
      openStream(onMessage as Channel<unknown>, () => ({
        count: HOSTS.length,
      })),
    'plugin:mihomo|ws_logs': ({ onMessage }) =>
      openStream(onMessage as Channel<unknown>, (tick) => ({
        type: 'info',
        payload: LOG_LINES[tick % LOG_LINES.length],
      })),
    'plugin:mihomo|ws_disconnect': ({ id }) => {
      window.clearInterval(streams.get(Number(id)))
      streams.delete(Number(id))
      return null
    },
  }

  const reported = new Set<string>()
  mockWindows('main')
  mockIPC(
    (cmd: string, args?: InvokeArgs) => {
      const handler = handlers[cmd]
      if (handler) return handler((args ?? {}) as Args)
      if (!reported.has(cmd)) {
        reported.add(cmd)
        console.debug('[tauri-mock] unhandled command:', cmd, args)
      }
      return null
    },
    { shouldMockEvents: true },
  )
  console.info('[tauri-mock] browser preview backend active')
}

if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) {
  installBrowserMock()
}
