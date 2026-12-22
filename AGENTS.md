# KeyPulse — Agent Entry Guide

KeyPulse 是面向多种键盘固件的本地物理按键数据项目（Phase 1：QMK + ZMK、macOS + Windows、Tauri 桌面端；首批键盘：X.Tips miniX 与 pskeeb5）。

**当前实际状态**：已落地离线 Rust workspace（`keypulse-core`、`keypulse-cli`）与 macOS miniX 实机冒烟脚本，支持 `KP` v0.1 `frame32` 解析、旧 `KS` 离线导入、`xtips-minix` profile 映射、摘要聚合与 macOS USB/serial 探测。实时 HID/serial 驱动、SQLite 存储、固件 v0 适配器与 Tauri 桌面应用处于后续阶段。

## 术语约定

- 文档正文优先使用：`按键数据`、`物理按键数据`、`按键事件`、`事件流`。
- 避免优先使用：`遥测`、`telemetry`。

## 架构硬边界（不可打破）

1. **三层解耦**：事件模型（协议语义）、Transport（Raw HID / USB serial / 离线导入）、设备 Profile（矩阵→position、手区、布局）严格分离；桌面端与聚合层只消费归一化事件流，禁止硬编码键盘型号或 UI 标签。
2. **本地优先与无键盘记录**：默认仅本地保存物理按键事实，不采集文本字符、窗口标题、焦点或系统键盘 hook；macOS 端不请求 Accessibility 权限。
3. **显式 capability，不在线兼容旧 `KS`**：在线协议以 `KP` v0.1 `frame32`（32B 小端，容忍首字节 `0x00` report ID 的 33B 输入）为准；`legacy_ks.rs` 与 `scripts/minix_live_capture.swift` 仅用于离线导入与冒烟采样。
4. **诚实区分硬件约束**：miniX `103c` 与 `072c` 共享 VID/PID `0x5262:0x4e4b` 与 serial，须结合 product name、`device_hello` 与实机事件流区分；ZMK 是一等固件，pskeeb5 右半边为 split central 且已有 `studio-rpc-usb-uart` 与 PS/2 trackpoint UART，不得默认占用 Studio RPC 流。
5. **文档与路径卫生**：协议/结构变更时同步更新白名单文档；禁止写入本机绝对路径或临时看板。

## 按需阅读路由

| 任务类型 | 先读文档 |
| --- | --- |
| 项目概览与本地命令 | [README.md](README.md) |
| 系统分层、数据流与 Crate 边界 | [docs/architecture.md](docs/architecture.md) |
| `frame32` 协议格式、枚举与解析校验 | [docs/protocol-v0.md](docs/protocol-v0.md) |
| 键盘 Profile、miniX / pskeeb5 映射 | [docs/device-profiles.md](docs/device-profiles.md) |
| QMK / ZMK 固件适配器与硬件约束 | [docs/firmware-adapters.md](docs/firmware-adapters.md) |
| Tauri 桌面接收端、驱动与 IPC 设计 | [docs/desktop-app.md](docs/desktop-app.md) |
| 产品范围、MVP 标准与阶段规划 | [docs/roadmap.md](docs/roadmap.md) |
| 上游仓库、源码真身与外部构建脚本 | [docs/references.md](docs/references.md) |

## 代码地图

```text
Cargo.toml                       # Rust workspace (edition 2021, resolver 2)
crates/
├── keypulse-core/
│   ├── src/lib.rs               # 公共导出入口
│   ├── src/protocol.rs          # KP v0.1 frame32 解析（32/33B、reserved 校验、哨兵值）
│   ├── src/legacy_ks.rs         # minix-insight 旧 KS v1 离线导入解析器
│   ├── src/profile.rs           # Profile / Hand / KeyPosition 及内置 xtips-minix
│   ├── src/summary.rs           # SummaryAggregator（热力图、左右手、u32 回绕、12h 过滤）
│   └── tests/offline_pipeline.rs # 旧 KS -> xtips-minix -> Summary 离线集成测试
└── keypulse-cli/
    └── src/main.rs              # `devices`（macOS ioreg/serial 探测）与 `replay`（SQLite/CSV）
scripts/
└── minix_live_capture.swift     # macOS IOKit Raw HID 旧 KS 冒烟采样脚本（输出 CSV）
```

## 验证命令

```bash
# Rust 改动必跑
cargo test
cargo clippy --all-targets --all-features -- -D warnings

# CLI 用法与离线回放冒烟（支持 minix-insight SQLite 或事件 CSV）
cargo run -p keypulse-cli -- --help
cargo run -p keypulse-cli -- replay <path/to/events.csv|minix-insight.sqlite3>

# macOS 设备探测 / miniX 实机采样（先关闭 Vial、WebHID 或 minix-insight）
cargo run -p keypulse-cli -- devices
swift scripts/minix_live_capture.swift --events 10 --output /tmp/keypulse/minix-live.csv
```

## 外部源码真身速记

- miniX 源码真身在 `xhugoliu/QMK-Keyboard`（`vial-qmk` 仅为构建工作树）；pskeeb5 在 `xhugoliu/zmk-config-pskeeb5`（本地 ZMK/Zephyr 状态在 `.zmk/`）。详见 [docs/references.md](docs/references.md)。
