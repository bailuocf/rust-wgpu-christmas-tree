# Rust + wgpu 26 圣诞树（GPU 粒子 / 性能 HUD）

一个原生桌面程序：Rust + **wgpu 26** + **WGSL** + **winit 0.30**。  
圣诞树由多层圆锥和树干构成，带 320+ 个螺旋彩灯实例、**4096 个由 compute shader 驱动的雪花粒子**，右上角有一块自绘的性能 HUD。

本项目不是浏览器 / WASM 项目，不使用 React Three Fiber、Three.js 等前端渲染方案。

## 特性

- 原生桌面渲染，基于 `wgpu 26`。
- 多层圆锥圣诞树 + 树干。
- 320+ 个螺旋彩灯实例，支持 billboard 与闪烁效果。
- 4096 个 GPU 粒子雪花，由 compute shader 更新位置。
- 自绘性能 HUD：FPS、帧时间、1% low、后端状态、粒子信息等。
- HUD 使用 CPU 位图字体上传纹理，不依赖 egui。

## 为什么 HUD 不使用 egui

常见 `egui-wgpu` 版本与 `wgpu` 的绑定版本并不总是同步，混用不同 crate 实例的 `wgpu::Device` 容易导致编译失败。  
因此本项目采用零额外 GUI 依赖的方案：CPU 端用 5×7 位图字体绘制到一张 RGBA 位图，通过 `Queue::write_texture` 上传，再用一个 alpha 混合 render pipeline 贴到画面上。

依赖关系大致为：`wgpu 26` / `winit 0.30` / `bytemuck` / `pollster` / `anyhow` / `log` / `env_logger`。  
具体版本请以项目中的 `Cargo.toml` 和 `cargo tree` 为准。

## 构建与运行

### Arch Linux 安装依赖

```bash
sudo pacman -S rustup base-devel vulkan-icd-loader vulkan-intel nvidia-utils mesa
sudo pacman -S libx11 libxcursor libxrandr libxi libxcb libxkbcommon libxkbcommon-x11 wayland
```

### 克隆并运行

```bash
git clone https://github.com/bailuocf/rust-wgpu-christmas-tree.git
cd rust-wgpu-christmas-tree
cargo run --release
```

建议使用 `--release`：4096 粒子的 compute pass 以及每帧 HUD 位图上传，在 debug 模式下可能明显掉帧。

## 环境变量

| 变量 | 作用 |
|---|---|
| `WGPU_BACKEND` | 选择后端，逗号分隔、大小写不敏感：`vulkan` / `vk` / `gl` / `opengl` / `gles` / `dx12` / `d3d12` / `metal` / `mtl` / `webgpu`。由 `Backends::from_env()` 读取。不设置时默认 `PRIMARY \| GL`。 |
| `PRESENT_MODE` | 控制垂直同步（VSync）策略。可选：`fifo`（垂直同步，锁定刷新率）、`mailbox`（三重缓冲，不锁帧但无撕裂）、`immediate`（立即呈现，极限帧率）。不设置时默认取显卡支持的第一个模式（通常无垂直同步，帧率极高）。 |
| `RUST_LOG` | 设为 `info` 时，会在终端打印当前后端、adapter 名称以及枚举到的后端信息。 |
| `WGPU_ADAPTER_NAME` | 可用于按名称选择 GPU。当前实现使用 `Instance::request_adapter`，如需读取该变量，可改用 `wgpu::util::initialize_adapter_from_env_or_default`。 |

### bash / zsh

```bash
export WGPU_BACKEND=gl
export RUST_LOG=info
export PRESENT_MODE=fifo   # 锁定垂直同步
cargo run --release
```

### fish

```fish
set -x WGPU_BACKEND gl
set -x RUST_LOG info
set -x PRESENT_MODE fifo
cargo run --release
```

### nushell

```nushell
$env.WGPU_BACKEND = "gl"
$env.RUST_LOG = "info"
$env.PRESENT_MODE = "fifo"
cargo run --release
```

## 按键

| 键 | 作用 |
|---|---|
| `F1` | HUD 总开关 |
| `F2` | 只切换 FPS 行 |
| `F3` | 只切换帧时间行 |
| `F4` | 只切换 1% low 行 |
| `F5` | 只切换后端面板 |
| `Esc` | 退出 |

每一行的 `[ON]` / `[OFF]` 前缀表示该分项开关状态。总开关关闭后，整块 HUD 会变为全透明。

## HUD 说明

示例布局：

```text
RUST + WGPU 26 / WGSL                  标题：技术栈
CHRISTMAS TREE - GPU PARTICLES         副标题
[ON] HUD MASTER   F1                   HUD 总开关状态 + 快捷键
[ON] FPS     2729.0                    平均帧率
[ON] FRAME    0.37 MS                  平均帧时间
[ON] 1% LOW   737.6 FPS                1% low 帧率
            1.36 MS                   1% low 对应的帧时间
[ON] BACKEND  VULKAN                   当前生效的后端
ADAPTER   <GPU 名称>                    实际选中的 GPU
DRIVER    <驱动信息>                    驱动字符串
RENDER BACKEND                         后端状态矩阵
  VULKAN ACTIVE    GL     READY
  DX12   N/A       METAL  N/A
  DX11   REMOVED (WGPU 26)
PARTICLES 4096  WIND +0.15  T 63.4     粒子数 / 当前风值 / 运行秒数
F2 FPS F3 MS F4 1% F5 GPU  ESC QUIT    快捷键提示
```

- `ADAPTER` / `DRIVER` 来自 `wgpu::AdapterInfo`，为运行时读取。
- `PARTICLES` 是 storage buffer 中的粒子总数。
- `WIND` 是风场参数，缓慢摆动。
- `T` 是程序启动后累计运行时间，单位为秒。
- HUD 每 6 帧刷新一次，避免每帧重画位图造成额外 CPU 开销。

### 统计口径

`FrameStat` 是一个 120 帧滚动环形窗口：

| 指标 | 算法 |
|---|---|
| `FRAME` | 窗口内所有帧时间的算术平均，单位 ms |
| `FPS` | `1000 / FRAME` |
| `1% LOW` | 将窗口内帧时间按降序排序，取最慢的 `ceil(n × 0.01)` 帧（至少 1 帧）求平均得到 ms，再换算为 FPS |

启动初期窗口未填满时，只统计已填充样本，不会用 0 拉低平均值。

### 为什么 FPS 可能很高与垂直同步控制

程序默认取显卡 `present_modes` 能力列表中的第一个。在 Linux Vulkan 上常见为 `Immediate` / `Mailbox`，没有垂直同步；主循环每帧 `request_redraw()` 全速运行，场景较轻时帧率会被推得很高（例如 2000+）。**这并不代表显示器真实刷新率**。

若想锁定到显示器刷新率（开启垂直同步），可以通过 `PRESENT_MODE` 环境变量来控制：

```bash
# 追求极限帧率（默认，无垂直同步）
cargo run --release

# 开启垂直同步，锁定显示器刷新率（比如 60 / 144 Hz）
PRESENT_MODE=fifo cargo run --release

# 三重缓冲（不锁帧，但减少画面撕裂）
PRESENT_MODE=mailbox cargo run --release
```

设置 `PRESENT_MODE=fifo` 后，你会看到右上角 HUD 中的 FPS 稳定在了你显示器的刷新率数值，且画面不会出现撕裂。

*(注：`fifo` 是所有平台都强制支持的标准模式；若设置 `mailbox` 或 `immediate` 但显卡不支持，程序会自动安全回退到默认模式。)*

## 后端状态矩阵：ACTIVE / READY / N/A / REMOVED

| 状态 | 含义 |
|---|---|
| `ACTIVE` | 当前进程正在使用的后端，来自 `AdapterInfo.backend` |
| `READY` | wgpu 在当前机器上成功枚举到该后端的 adapter，可切换使用，但当前未使用 |
| `N/A` | wgpu 支持该后端，但当前平台枚举不到 |
| `REMOVED` | 该后端在当前 wgpu 版本中已被移除 |

HUD 显示名称与 `wgpu::Backend` 枚举的对应关系：

| HUD 显示 | wgpu 枚举变体 | 说明 |
|---|---|---|
| `VULKAN` | `Backend::Vulkan` | Linux / Windows / Android 等平台支持；macOS 可通过 MoltenVK |
| `OPENGL`（矩阵中缩写 `GL`） | `Backend::Gl` | 涵盖 OpenGL 3.3+ / OpenGL ES 3.0+ / WebGL2 |
| `DX12` | `Backend::Dx12` | 仅 Windows 10+ |
| `METAL` | `Backend::Metal` | 仅 macOS / iOS |
| `DX11` | 不存在 | 已在较新的 wgpu 中移除 |
| 未列 | `Backend::BrowserWebGpu` | 浏览器 WebGPU，通常只在 wasm 目标出现 |
| 未列 | `Backend::Noop` | 测试用哑后端，不真正渲染 |

说明：

- `VULKAN ACTIVE`：默认 `Backends::PRIMARY | GL`，Linux 上通常 Vulkan 为当前后端。
- `GL READY`：表示已就绪、可用但当前未使用；设置 `WGPU_BACKEND=gl` 后可切换为 `ACTIVE`。
- `DX12 N/A`：D3D12 属于 Windows 平台能力，Linux 上通常枚举不到。
- `METAL N/A`：Apple 专有图形 API，通常只在 macOS / iOS 出现。
- `DX11 REMOVED (WGPU 26)`：当前 wgpu 版本已没有 DX11 后端枚举变体。HUD 中这一行为说明文字，其余状态来自运行时枚举结果。

### 后端切换示例

#### bash / zsh

```bash
# 默认
cargo run --release

# 切换 OpenGL
export WGPU_BACKEND=gl
cargo run --release

# 在不支持的平台上强行指定后端，可能启动时报找不到 adapter
export WGPU_BACKEND=dx12
cargo run --release
```

#### fish

```fish
# 默认
cargo run --release

# 切换 OpenGL
set -x WGPU_BACKEND gl
cargo run --release

# 在不支持的平台上强行指定后端，可能启动时报找不到 adapter
set -x WGPU_BACKEND dx12
cargo run --release
```

#### nushell

```nushell
# 默认
cargo run --release

# 切换 OpenGL
$env.WGPU_BACKEND = "gl"
cargo run --release

# 在不支持的平台上强行指定后端，可能启动时报找不到 adapter
$env.WGPU_BACKEND = "dx12"
cargo run --release
```

## 文件结构

```text
Cargo.toml                依赖配置
src/main.rs               winit 0.30 ApplicationHandler、按键、事件循环
src/common.rs             WGSL 公共结构体、EffectParams、FrameStat、HudToggle、BackendInfo、矩阵
src/geometry.rs           程序化圆锥树 / 彩灯实例 / 雪花粒子初始状态
src/renderer.rs           wgpu 初始化、pipeline、compute pass、render pass、HUD 上传
src/hud.rs                5×7 位图字体 + CPU 端 HUD 位图绘制
shaders/tree.wgsl         树体
shaders/lights.wgsl       彩灯 billboard + 闪烁
shaders/snow.wgsl         雪花 compute：下落 / 风场 / 越界重生
shaders/snow_render.wgsl  雪花 billboard 绘制
shaders/hud.wgsl          HUD 贴图采样
```

WGSL 的 `Globals` / `Particle` 结构体定义在 `common.rs` 中，以字符串常量形式提供，运行时拼接到各 shader 前面，避免 Rust 与 WGSL 之间重复维护结构体布局。

## 截图

![运行截图](./assets/screenshot.png)

## 已知限制

- `enumerate_adapters` 仅在原生目标可用；本项目为原生桌面程序，不直接编译到 wasm。
- 无音频、无后期 Bloom、无照片挂树、无手势控制。
- HUD 为自绘位图方案，不是通用 GUI 框架。

## License

本项目采用 [MIT](LICENSE) 许可证。