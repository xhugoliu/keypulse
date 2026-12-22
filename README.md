<a id="zh"></a>

# KeyPulse

<p align="center"><a href="#en">English</a></p>

KeyPulse 是一个面向多种键盘固件的物理按键数据项目。支持接入的键盘固件会把物理按键活动上抛给桌面接收端，用户可以在不读取系统文本输入的前提下，观察打字负载、按键热力图、层使用情况、按住时长和人体工学趋势。

项目目前处于“文档先行 + 离线核心落地”的早期阶段。仓库已经有最小 Rust core 和 CLI，用来先验证协议解析、旧 miniX 数据导入、profile 映射和基础聚合，再接入实时 HID、serial 与桌面应用。

## 范围

第一阶段范围：

- 固件体系：QMK 和 ZMK。
- 桌面平台：macOS 和 Windows。
- 应用外壳：Tauri 桌面应用，Rust 作为后端。
- 首批键盘：X.Tips miniX 和 pskeeb5。
- 核心数据：物理按键事件、层状态、设备身份、transport 健康状态、本地聚合指标。

第一阶段暂不做：

- Linux 打包。
- 移动端应用。
- 云同步。
- 系统级键盘监听。
- 推断或保存用户输入的文本。
- 兼容 `minix-insight` 实验阶段使用的 `KS` 报文。

## 设计目标

- Raw HID 只是 transport 的一种，不是协议本身。
- 核心事件模型不绑定 QMK、ZMK、矩阵形状或 USB 接口类型。
- 为受限固件提供低开销的二进制帧。
- 固件适配器要足够小，可以轻量接入现有 keymap 或模块。
- 所有按键数据默认只保存在本地。
- 设备 profile 负责描述布局、手区、物理位置和展示名称，不把这些写死进应用代码。
- 优先使用显式 capability，而不是让接收端猜。

## 文档索引

- [架构](docs/architecture.md) - 系统层次、当前代码与目标边界、数据流。
- [Protocol v0 草案](docs/protocol-v0.md) - 逻辑事件模型、`frame32` 报文与 transport profile。
- [固件适配器](docs/firmware-adapters.md) - QMK 和 ZMK 的接入策略与硬件约束。
- [桌面应用](docs/desktop-app.md) - 面向 macOS 和 Windows 的 Tauri 接收端设计。
- [设备 Profiles](docs/device-profiles.md) - profile 职责与首批键盘（miniX / pskeeb5）映射计划。
- [路线图与 MVP](docs/roadmap.md) - 问题背景、MVP 标准、当前进展与分阶段计划。
- [参考资料](docs/references.md) - 上游仓库、外部构建链路与实验记录。

## 相关项目

KeyPulse 的设计直接建立在 miniX、pskeeb5 以及它们现有构建链路之上。相关 GitHub 仓库、本地工作区、工具链目录和脚本入口见 [参考资料](docs/references.md)。

## 本地开发

运行测试和静态检查：

```bash
cargo test
cargo clippy --all-targets --all-features -- -D warnings
```

探测已连接的 USB 与 serial 候选设备（macOS）：

```bash
cargo run -p keypulse-cli -- devices
```

回放 `minix-insight` 历史事件库：

```bash
cargo run -p keypulse-cli -- replay "$HOME/Library/Application Support/Minix Insight/minix-insight.sqlite3"
```

`replay` 也可以读取 `minix-insight` 导出的原始事件 CSV。当前 CLI 默认使用 `xtips-minix` profile，输出 press、active positions、左右手负载、按住时长和 top positions。

miniX 实机冒烟采样：

```bash
swift scripts/minix_live_capture.swift --events 10 --output /tmp/keypulse/minix-live.csv
cargo run -p keypulse-cli -- replay /tmp/keypulse/minix-live.csv
```

采样时请关闭 Vial、WebHID 页面或正在运行的 `minix-insight`，它们会占用同一个 Raw HID interface。

## 核心想法

KeyPulse 把三件事拆开：

1. 事件模型：物理键盘活动到底表示什么。
2. Transport：固件如何把事件发送到主机。
3. Profile：如何解释设备的矩阵、位置、手区和布局。

这是最重要的架构决策。这样 QMK 可以使用 Raw HID，ZMK 可以使用更自然的 USB serial 或自定义 HID，桌面应用仍然只消费一条归一化事件流。

## 许可证

[MIT](./LICENSE)

---

<a id="en"></a>

# KeyPulse

<p align="center"><a href="#zh">简体中文</a></p>

KeyPulse is a physical key-data project spanning multiple keyboard firmwares. Supported firmwares emit physical key activity to a desktop receiver so you can inspect typing load, key heatmaps, layer usage, hold durations, and ergonomic trends without ever reading system text input.

The project is currently in an early "docs-first + offline core" stage. The repository already includes a minimal Rust core and CLI to validate protocol parsing, legacy miniX data import, profile mapping, and basic aggregation before integrating live HID, serial, and the desktop app.

## Scope

Phase 1 scope:

- Firmware ecosystems: QMK and ZMK.
- Desktop platforms: macOS and Windows.
- App shell: Tauri desktop app with a Rust backend.
- Initial keyboards: X.Tips miniX and pskeeb5.
- Core data: physical key events, layer states, device identity, transport health, and local aggregated metrics.

Out of scope for Phase 1:

- Linux packaging.
- Mobile apps.
- Cloud sync.
- System-level keylogging.
- Inferring or storing typed text.
- Backward compatibility with the experimental `KS` packet format from `minix-insight`.

## Design Goals

- Raw HID is just one transport, not the protocol itself.
- The core event model is decoupled from QMK, ZMK, matrix geometry, or USB interface types.
- Low-overhead binary framing suitable for constrained firmware.
- Small firmware adapters that drop cleanly into existing keymaps or modules.
- All key data stays strictly local by default.
- Device profiles describe layout, hand zones, physical positions, and display labels instead of hardcoding them in application logic.
- Prefer explicit capabilities over receiver-side guesswork.

## Documentation Index

- [Architecture](docs/architecture.md) — System layers, current vs target boundaries, and data flow.
- [Protocol v0 Draft](docs/protocol-v0.md) — Logical event model, `frame32` wire format, and transport profiles.
- [Firmware Adapters](docs/firmware-adapters.md) — QMK and ZMK integration strategies and hardware constraints.
- [Desktop App](docs/desktop-app.md) — Tauri receiver design for macOS and Windows.
- [Device Profiles](docs/device-profiles.md) — Profile responsibilities and initial keyboard plans (miniX / pskeeb5).
- [Roadmap & MVP](docs/roadmap.md) — Problem statement, MVP criteria, current progress, and phased milestones.
- [References](docs/references.md) — Upstream repositories, external build pipelines, and experiment notes.

## Related Projects

KeyPulse builds directly on miniX, pskeeb5, and their existing build pipelines. See [References](docs/references.md) for related GitHub repositories, local workspaces, toolchain paths, and script entry points.

## Local Development

Run tests and lints:

```bash
cargo test
cargo clippy --all-targets --all-features -- -D warnings
```

Probe host-visible USB and serial keyboard candidates (macOS):

```bash
cargo run -p keypulse-cli -- devices
```

Replay a historical `minix-insight` SQLite database:

```bash
cargo run -p keypulse-cli -- replay "$HOME/Library/Application Support/Minix Insight/minix-insight.sqlite3"
```

`replay` also accepts raw event CSV exports from `minix-insight`. By default, the CLI uses the `xtips-minix` profile and reports presses, active positions, left/right hand load, hold durations, and top positions.

Live smoke capture on miniX hardware:

```bash
swift scripts/minix_live_capture.swift --events 10 --output /tmp/keypulse/minix-live.csv
cargo run -p keypulse-cli -- replay /tmp/keypulse/minix-live.csv
```

Close Vial, WebHID tabs, or a running `minix-insight` instance while sampling, as they compete for the same Raw HID interface.

## Core Idea

KeyPulse separates three concerns:

1. **Event model**: What physical keyboard activity represents.
2. **Transport**: How firmware delivers events to the host.
3. **Profile**: How to interpret a device's matrix, physical positions, hand zones, and layout.

This is the foundational architectural decision: QMK can use Raw HID while ZMK uses USB serial or custom HID, yet the desktop app always consumes a single normalized event stream.

## License

[MIT](./LICENSE)
