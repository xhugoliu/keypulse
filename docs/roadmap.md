# 路线图与 MVP

## 问题与产品定位

键盘固件能比主机输入 API 更准确地观察物理按键活动：哪个开关位置发生了变化、何时变化、当时处在哪一层、按住了多久，而不受操作系统输入法、快捷键重映射或文本抽象的干扰。早期实验项目 `minix-insight` 验证了这条路径在一把 QMK 键盘上的价值；KeyPulse 的目标是把这一能力推广到 QMK / ZMK 多种固件体系和 macOS / Windows 桌面接收端。

核心原则：

- **物理优先**：先保存位置与矩阵事实，再计算派生指标。
- **本地优先**：默认不采集文本输入、不上传数据、不依赖系统级键盘 hook 或 macOS Accessibility 权限。
- **三层解耦**：事件模型、Transport 与设备 Profile 分离，新增键盘不需要重写应用。
- **状态诚实**：接口占用、协议不支持、profile 缺失、控制器未刷入事件固件等状态都应明确暴露。

## MVP 达成标准

- 启用 KeyPulse v0 的 miniX QMK 固件能通过 Raw HID 发出 `KP` `frame32` 事件。
- Tauri 桌面应用可在 macOS 与 Windows 上接收事件，并附加主机时间戳写入本地 SQLite。
- `xtips-minix` profile 能渲染物理热力图、今日统计、7 日趋势、左右手负载与按住时长。
- 协议与 profile 模型不写死在 miniX 上，且 pskeeb5 的 ZMK 适配路径验证可行。

## 当前已落地基线

以下能力已在仓库中实现并通过单元测试（详见 [架构](architecture.md)）：

- **协议与设计文档**：`frame32` v0.1 草案、QMK/ZMK 适配器边界、miniX（`103c`/`072c`）与 pskeeb5 硬件约束梳理。
- **`keypulse-core`**：`KP` v0.1 `frame32` 解析（支持 32/33 字节与保留字节校验）、旧 `KS` 离线导入解析、`xtips-minix` 视觉顺序位置与手区映射、`SummaryAggregator`（含 `u32` 计时回绕与 >12h 异常长按过滤）。
- **`keypulse-cli` 与采样脚本**：macOS `devices` USB/serial 探测（含 miniX 双控制器提示）、`replay` 离线回放 `minix-insight` SQLite/CSV、`scripts/minix_live_capture.swift` 实机冒烟采样。

## 分阶段计划

### Phase 1 - 桌面骨架与本地存储

- 建立 Tauri 桌面应用（`apps/desktop-tauri`）与本地 SQLite 存储层（`keypulse-storage`）。
- 接入 `keypulse-core` 离线回放与模拟事件导入，在不接硬件时完整渲染今日摘要、7 日趋势、按住时长、active positions、左右手负载与热力图。
- 建立解析、存储与聚合的回归测试。

### Phase 2 - miniX QMK Raw HID 端到端

- 在 QMK 侧落地可复用 KeyPulse adapter helper，显式声明 build 开关（不依赖 `VIA_ENABLE` 间接开启 `RAW_ENABLE`）。
- 将 miniX 从旧 `KS` 迁移到 `KP` v0.1（包含 `device_hello` 与 controller role/source side 声明）。
- 实现 macOS 与 Windows Raw HID discovery（`keypulse-hid`），正确展示 `interface busy`（Vial/WebHID 占用）与未刷入事件固件状态。
- 落地外部 `xtips-minix` profile 文件，统一解释 `103c` 与 `072c` 共享布局。

### Phase 3 - QMK 泛化

- 稳定 QMK adapter API 并补充接入指南。
- 新增第二把 X.Tips QMK/Vial 键盘 profile，验证无需改动应用代码即可接入，并检查 flash 空间开销。

### Phase 4 - pskeeb5 ZMK 接入与固化

- 为 pskeeb5 构建 ZMK adapter/module 原型，优先从右半边 split central 发射物理 position 与 layer 状态事件（不在固件侧解释 hold-tap、combos 或 pointing 行为）。
- 在独立 USB CDC ACM、复用 ZMK Studio RPC 与 custom HID 之间实测选定不干扰 ZMK Studio、BLE split、encoder 与 PS/2 trackpoint 的 transport。
- 落地 `pskeeb5` profile 并在 macOS / Windows 上验证稳定性与分体 `source_side` 语义。

### Phase 5 - 产品打磨与后续扩展

- 诊断面板、profile 管理、原始事件与统计导出、应用内隐私说明与 macOS/Windows 安装包。
- 远期探索（MVP 后按需评估）：BLE transport、Linux 支持、profile 编辑器、分层热力图、hold-tap 时序分析与多键盘对比。
