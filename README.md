<h1 align="center">
  <img src="./src-tauri/icons/icon.png" alt="Verge I-168" width="128" />
  <br>
  Verge I-168
</h1>

<h3 align="center">
基于 <a href="https://github.com/clash-verge-rev/clash-verge-rev">Clash Verge Rev</a> v2.6.0 的个人修改版
</h3>

<p align="center">
An unofficial, personal modification of Clash Verge Rev v2.6.0 for Windows.
</p>

> [!IMPORTANT]
> 这是**非官方**修改版，与 Clash Verge Rev 官方项目无关。使用中遇到的问题请不要反馈给官方。
> 首次切换请先卸载旧版并保留用户数据，详见[安装前须知](#安装前须知)。

## 修改内容

### 代理流量统计

首页新增「代理流量」卡片，显示**今日 / 本月 / 累计**三栏，每栏都有总量和上下行分项。

- **只统计经过代理节点的流量**：
  - 不计入 `DIRECT`、`REJECT` 等内置出口；
  - 按出口的实际类型判断，所以自定义的直连别名也能识别；
  - 不计入内核自身的连接；
  - 链式代理（`dialer-proxy`）按一条连接计，不会重复计算。
- **流量日历**：点卡片右上角的日历图标，每个日期下面显示当天的代理流量。点两个日期可以查看这段时间的合计，至少要选两天。日历只用来查询，不会修改任何数据。
- **后台持续统计**：关闭窗口、进入轻量模式后照常计数。数据按天保存在应用数据目录下的 `proxy-traffic.json`，退出或重启时会先保存。统计文件损坏时，原文件会先备份，再从零开始记。
- **清零**：卡片右上角可以清零，需要确认。
- 统计值是**估算**：每秒采样一次，两次采样之间就结束的短连接可能漏计，**不能当作机场账单**。

### 异常提醒

下面这些情况，**不是你在软件里主动操作**引起的，就会弹出 Windows 通知；同时托盘图标会换成灰底，鼠标悬停时显示具体是哪一项出了问题。

| 情况                                   | 发现时间      |
| :------------------------------------- | :------------ |
| 系统代理被关闭，或被其他软件改掉       | 约 6 秒       |
| TUN 虚拟网卡消失、停用或没有分到地址   | 约 6 秒       |
| 内核意外退出没能恢复，或与内核的连接丢失 | 立即          |
| 内核崩溃后，被服务自动重启成功         | 约 5 秒       |

- 恢复后会再通知一次，托盘图标也会变回原样。同一个问题只提醒一次。
- 你在软件里主动关闭系统代理或 TUN、重启内核、切换订阅、正常退出，都**不会**触发提醒。
- **只提醒，不断网**：本功能不会修改防火墙、路由或任何网络设置。
- 系统代理的检查范围：全局代理的每一个协议（含 HTTP 和 HTTPS）都必须指向 Clash；另外，如果有别的程序开了 PAC 自动代理，盖过了全局代理，也算异常。

### 外观

- 新的潜艇图标。托盘图标用颜色区分状态：红色是普通状态，蓝色表示系统代理已开启，绿色表示 TUN 已开启，**灰色**表示出现异常。
- 侧边栏标志改成 `Verge I-168`。

### 其他

- **禁用应用内更新**：避免被官方安装包覆盖。设置里的「自动检查更新」开关也设成了不可用。
- **浏览器预览**：开发时可以在浏览器里直接打开界面查看（见[开发](#开发)）。

## 安装前须知

- **暂不提供安装包**，需要[从源码构建](#从源码构建)。
- 只在 **Windows x64** 上构建和测试过。
- Windows 版使用独立的产品名 Verge I-168 和程序名 `verge-i168.exe`，与 Clash Verge 共用用户数据和系统服务。请勿并存。
- 首次迁移或切回官方版时，先备份 `%APPDATA%\io.github.clash-verge-rev.clash-verge-rev`，退出并卸载原程序，**不要勾选删除用户数据**。安装后检查服务、TUN 和系统代理，必要时重新安装服务或重新固定任务栏图标。
- 后续 Verge I-168 版本可沿用同一安装目录。界面版本 `2.6.0-I168.1` 表示上游版本和修改版修订号，Windows 安装版本从 `1.0.0` 独立递增。

## 从源码构建

需要准备：

- [Tauri 2 在 Windows 上的依赖](https://v2.tauri.app/start/prerequisites/)：MSVC 生成工具和 WebView2
- Rust `1.100.1`，版本由 `rust-toolchain.toml` 指定
- Node.js 和 pnpm `12.29.0`

```shell
pnpm i
pnpm run prebuild   # 下载 mihomo 内核等资源到 src-tauri/sidecar
pnpm build          # 生成的安装包在 target/release/bundle/nsis/
```

## 开发

```shell
pnpm web:dev        # 只启动前端，在浏览器里打开，使用开发用的假数据
pnpm dev            # 启动完整的桌面版（调试模式）
```

> [!WARNING]
> `pnpm dev` 跟官方版用的是同一个标识符和同一个系统服务，会跟正在运行的 Clash Verge 冲突。调整界面时建议用 `pnpm web:dev`。

开发规范见 [CONTRIBUTING.md](./CONTRIBUTING.md)。这份文档沿用上游，Issue/PR 流程以上游为准。

## 与上游的关系

- 基线是 clash-verge-rev `v2.6.0`，对应提交 `a5f58a7f`，从 2026-12-17 开始修改。
- 全部修改可以用 `git log 136ba4d8cd12..main` 查看。
- 上游仓库地址：<https://github.com/clash-verge-rev/clash-verge-rev>。上游功能、常见问题请看[官方文档](https://clash-verge-rev.github.io/)。
- `docs/` 目录里的多语言 README 和预览图都是上游原版，描述的是官方版。

### 致谢

感谢 [Clash Verge Rev](https://github.com/clash-verge-rev/clash-verge-rev) 及其上游项目：
[zzzgydi/clash-verge](https://github.com/zzzgydi/clash-verge)、
[tauri-apps/tauri](https://github.com/tauri-apps/tauri)、
[MetaCubeX/mihomo](https://github.com/MetaCubeX/mihomo)、
[Dreamacro/clash](https://github.com/Dreamacro/clash)、
[Fndroid/clash_for_windows_pkg](https://github.com/Fndroid/clash_for_windows_pkg)、
[vitejs/vite](https://github.com/vitejs/vite)。

---

## 免责声明

- 本项目是个人修改版，**与 Clash Verge Rev 官方及其开发者无关**，也没有得到官方的认可或支持。使用本修改版遇到的问题，请不要反馈给官方。
- 本软件**按「现状」提供，不附带任何担保**。因使用本软件造成的任何损失，作者不承担责任，详见 GPL-3.0 第 15、16 条。
- 本软件只是一个网络代理客户端，不提供任何代理服务或节点。请在遵守你所在地法律法规的前提下使用。
- 流量统计是本地估算值，仅供参考，以服务商的统计为准。
- 异常提醒只负责通知，不能保证流量一定不会直连。

## 隐私

和上游一样，本软件不收集任何用户数据。配置、日志和流量统计都只保存在你自己的电脑上。详见[隐私政策](./PRIVACY.md)（沿用上游）。

## 许可证

本项目沿用上游的 [GPL-3.0](./LICENSE) 许可证。修改过的文件和修改内容可以在 Git 历史中查看。
