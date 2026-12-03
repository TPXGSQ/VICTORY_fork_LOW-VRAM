# VICTORY_fork_LOW VRAM

**面向 4 GB 显存 / 16 GB 内存的笔记本，把 Xbox Series S 兼容层（[VIctory](https://github.com/Marvisak/VIctory)）调到能玩的分支。**
内部 640×360 / 960×540 / 1280×720 渲染，DLSS 放大到 1920×1080，可叠加 FSR 3 帧生成。

**v1.0.1 新增两项重点能力：**

- **1440p 启动器**：提供 `2560x1440_DLSS_性能.cmd` 与 `2560x1440_DLSS_超级性能.cmd`，用于验证 Series X 的 1440p 输出路径。4 GB 卡实测仅 **3.7–3.9 fps**，属于实验档位，不是推荐游玩配置。
- **标题 30 帧上限解除（菜单与世界均生效）**：默认无上限（`VICTORY_FRAME_INTERVAL_MS=0`）。菜单/标题画面实测 **192–196 fps**；世界内同样不再被 30 fps 节流，只是受 GPU 与内存限制，实测仍约 5–12 fps。可设 `16` 限制到 60 fps。

> 全部数字来自一台 **Windows 10 22H2 · 16 GB 内存 · RTX 3050 Laptop 4 GB**：
> 原生稳定 **5–12 fps**，开 FSR 3 帧生成后稳定 **8–24 fps**，加载大量新资源时**可能跌到 1 fps**。

**不想自己编译？** 直接下 [v1.0.1 的 `victory.exe`](https://github.com/TPXGSQ/VICTORY_fork_LOW-VRAM/releases/tag/v1.0.1)（13.3 MB，SHA-256 `292e7f43da557d15ac189148ec2bad1bb5d1f625893458f5e35e9d1075b25f8a`），它启动后第一行也会打印自己的哈希，可以对照。同一 Release 里还有 `bindings.ini`（`LookSpeed = 1`）、`play-author.ps1` 和六个启动脚本。旧版 v1.0.0 仍在 [Releases](https://github.com/TPXGSQ/VICTORY_fork_LOW-VRAM/releases)。

## v1.0.1 更新说明（2026-12-03）

- **视角**：方向键推动右摇杆的默认力度改为 `LookSpeed = 1`（推满）。**只影响方向键**；鼠标仍由 `Sensitivity = 0.135` 控制，保留原有平滑、惯性和满量程，不会被推满或缩放。两者同时输入时相加，并限制在摇杆范围内。
- **水面回读**：补上海洋高度图所需的 XOR 布局寻址、render-target 写入登记，以及按数据特征拒收全零、常量、非有限值和异常大值的保护，避免坏高度图把船弹飞。内陆纹理与 render-target 回读可分别开关。
- **诊断**：加入默认关闭的 `readwatch` 页保护读取诊断；日常运行保持 `VICTORY_READ_WATCH=0`，否则会明显拖慢世界帧率。
- **性能与档位**：加入标题 30 fps 上限解除（菜单与世界均生效；菜单/标题 30 → 192–196 fps，世界不再被 30 fps 限制，但仍受硬件瓶颈约束）、显存堆预算调整，以及 1080p / 1440p DLSS 启动档位；1440p 两档在 4 GB 卡上仅作验证。
- **仍未解决**：远处 NPC 船可能在开局被抛向空中、靠近后原地抖动；玩家自己的船与游泳已验收正常。详见 [完整改动与未采纳方向](docs/CHANGES-CN.md)。

> 本仓库**不含任何游戏文件、资源或代码**。你需要自己合法持有的游戏副本。与游戏开发商、发行商无任何关系，也未获其认可。

---

## ⚠️ 开始之前：必须把 DLSS 模型预设设为「使用 3D 应用程序设置」

**不照做这一条，游戏一定会黑屏，且日志里满是 `0xBAD00005`。**

**NVIDIA 控制面板**（或 NVIDIA App）→ **管理 3D 设置** → **程序设置** → 选中 `victory.exe`：

| 设置项 | 必须的值 |
|---|---|
| **DLSS 模型预设**（DLSS Model Presets / DLSS Override - Model Presets） | **使用 3D 应用程序设置**（Use the 3D application setting） |
| DLSS 覆盖 · 超分辨率（DLSS Override - Super Resolution） | **关闭 / 不使用覆盖** |
| DLSS 覆盖 · 帧生成（DLSS Override - Frame Generation） | **关闭 / 不使用覆盖** |
| DLSS 覆盖 · 其余各项 | **关闭 / 不使用覆盖** |

**为什么**：一旦开启覆盖，NVIDIA App 会加载它自己的一套 Streamline 插件；NGX 随后对**每一个** DLSS 档位都回报“最优渲染尺寸 = 1920×1080”，而我们实际只渲染 640×360 / 960×540 / 1280×720，于是每次 `NGX evaluate feature` 都返回 `0xBAD00005`（`NVSDK_NGX_Result_FAIL_InvalidParameter`）。层会打印 `DLSS: the driver refused nearly every upscaling, which leaves the picture black`，然后关掉 DLSS —— 画面全黑，菜单正常。

这不是本项目源码能绕过的（插件内部行为）。实测：同一份 `victory.exe`、同一套参数，**把覆盖关掉后 `0xbad00005` 立刻消失**，日志变成 `DLSS per frame: 1.00 upscalings by DLSS, 0.00 failed`。细节见 [docs/DLSS-MODEL-PRESET.md](docs/DLSS-MODEL-PRESET.md)。

---

## 这个分支做了什么

在本机（RTX 3050 Laptop 4 GB / i5-12450H / 16 GB）逐项实测，只保留真的变快或真的变清楚的改动：

| 方向 | 内容 |
|---|---|
| **三档渲染比例** | 640×360（1/3，ultra performance）、960×540（0.5，performance）、1280×720（2/3，quality），全部输出 1920×1080 |
| **DLSS 真接管** | 修掉档位与比例不一致：DLSS 路径下不写 `VICTORY_RENDER_SCALE`，由 preset 决定场景尺寸，比率钉在 NGX 能接受的点上 |
| **帧生成** | 3050 是 Ampere，没有 DLSS FG 需要的光流硬件，因此走项目自带的 **FSR 3 帧插值**（`VICTORY_FSR_FRAMEGEN=1`），2× 显示 |
| **纹理分帧预算** | `192 MB / 250 ms` 折中值（32 ms 的实验更差，已证伪并回退） |
| **键鼠重映射** | 右摇杆视角可由**方向键**推动（鼠标照旧可用，两者叠加）；小键盘 8/2/4/6 → 十字键；`Shift` → LS；`Space` → A（跳跃） |
| **窗口与读数** | 带标题栏的窗口，标题栏即性能计：`N fps (frame gen 2N fps) 130 ms/frame` |

### 测试机（下面所有数字都来自这一台，不是别的机器）

| 项 | 配置 |
|---|---|
| **系统** | **Windows 10 家庭中文版 22H2（build 19045），64 位** |
| **内存** | **16 GB**（15.8 GB 可用，页面文件在 SSD） |
| **显卡** | **NVIDIA GeForce RTX 3050 Laptop，4 GB 显存**（4096 MiB；`nvidia-smi` 读到的就是 3050，本机上报的型号被伪装成了 RTX 5070，别被设备管理器骗了） |
| CPU | Intel Core i7-11800H（8 核 16 线程） |
| 游戏档位 | Series S，DLSS 放大到 1920×1080 |

### 帧率（走路穿城，非菜单）

| 情况 | 帧率 |
|---|---|
| **原生渲染，稳定时** | **5–12 fps** |
| **开启 FSR 3 帧生成后，稳定时** | **8–24 fps**（最高 24，最低 8） |
| **加载大量新资源时** | **可能跌到 1 fps** |

最后一档是正常的：首次进新区域、快速穿越、纹理与着色器流式加载时，进程在 16 GB 里换页，会掉到 1 fps 并持续几秒到几十秒，之后回到上面的区间。别把它当成崩溃或配置错误。

### 标题自带的 30 帧上限已解除

这个标题在 Series X 的图形设置里写死 30 fps：它把那个数字换成帧时间，再换成 `SetFrameIntervalX` 的 33,333 µs，另外还有一个跑在 `QueryPerformanceCounter` 上的限制器和模拟的最小步长。四个点一起改才安全（只改帧钟不改限制器，一帧超过 33.3 ms 就要等下一个 tick，present 锁在 66.7 ms；只改帧率不改模拟步长，菜单会变 2 倍速）。

本分支移植了 [TrustNo1/Darner](https://codefloe.com/TrustNo1/Darner) 的做法（`apps/victory/src/frame_rate.rs`）：三个读点、改前逐段 BLAKE3 校验、任一处不符就一处都不改。默认 `VICTORY_FRAME_INTERVAL_MS=0`，也就是**无上限**：

| 开关 | 含义 |
|---|---|
| `VICTORY_FRAME_INTERVAL_MS=0` | 无上限（默认）：帧钟和标题都不再等 33.3 ms |
| `VICTORY_FRAME_INTERVAL_MS=16` | 双方都按 60 fps 走（笔记本想压温度就设这个） |
| `VICTORY_TITLE_FPS=off` | 只改我们的帧钟，标题保持 30（对照用） |

实测：菜单/标题画面从被压着的 30 fps 变成 **192–196 fps**；**世界内同样解除了 30 fps 节流**，只是那 200 ms 一帧主要耗在 GPU 合成、采样与内存换页上，所以帧数几乎不变（5.0 对 4.9）。也就是说这条修的是整个标题的"天花板"，不是硬件决定的"地板"。

### 档位怎么选（名字 = 输出分辨率 + DLSS 档位）

除 `*_NOFG` 基线外，每个档位都内置 **FSR 3 帧生成 2×**。

| 配置 | 输出 / 场景 | 定位 |
|---|---|---|
| `1920x1080_DLSS_质量.cmd` | 1920×1080 / 1280×720 | 最清晰，帧数最低 |
| `1920x1080_DLSS_性能.cmd` | 1920×1080 / 960×540 | 清晰度与帧数的平衡点，**推荐先用这个** |
| `1920x1080_DLSS_超级性能.cmd` | 1920×1080 / 640×360 | 显示帧率最高；代价是画面最软、快速转视角有拖影 |
| `1920x1080_DLSS_超级性能_无帧生成.cmd` | 同上，不带插帧 | 帧数上限探针，A/B 基线 |
| `2560x1440_DLSS_性能.cmd` | 2560×1440 / 1280×720 | Series X 输出突破；4 GB 卡实测 3.7 fps，只作验证 |
| `2560x1440_DLSS_超级性能.cmd` | 2560×1440 / 853×480 | 同上，实测 3.9 fps：瓶颈是 1440p 输出本身 |

两个非 DLSS 的旧路径保留着（`1920x1080_无DLSS_自带放大.cmd` 与 `..._720P.cmd`）：走标题自己的时态放大器，**没有帧生成**（FSR 3 插帧要求 DLSS 负责放大）。

1440p 两档在 4 GB 卡上不可玩，原生 1440p（不开 DLSS）会直接 `GPU device removed (0x887A0005)`；想玩 1440p 需要更大显存的卡。

插帧只提升**显示**流畅度，不降低单帧渲染成本：标题栏的 `ms/frame` 不会变，第一个数（真实渲染帧率）甚至会因为插帧占用 GPU 而下降。

**瓶颈不在放大，在内存**：进程工作集 12.3–12.4 GB / 16 GB，系统可用低到 131–307 MB，Pages/sec 峰值 20 万，每帧 5 MB 的回写要 18–32 ms 是在等页面换入。所以别指望换放大器能带来质变。

---

## 安装

### 1. 准备（都需要你自己提供）

| 东西 | 放哪 |
|---|---|
| 你的游戏副本（`game_scarlett_master.exe` 之类） | 游戏目录 |
| 本项目的 `victory.exe`（自己编译，或下 [Release](https://github.com/TPXGSQ/VICTORY_fork_LOW-VRAM/releases/latest) 里的产物） | 游戏目录 |
| `bindings.ini`、`play-author.ps1`、`1920x1080_DLSS_*.cmd` | 游戏目录（把 `launchers\` 里的东西摊进去） |
| **Streamline** 的 DLL（`sl.interposer.dll` 等） | 游戏目录 `nvidia-sdk\Streamline\bin\x64\`，或设 `VICTORY_STREAMLINE_DIR` |
| **FidelityFX** 的 `amd_fidelityfx_loader_dx12.dll`、`amd_fidelityfx_framegeneration_dx12.dll` | 游戏目录 `fidelityfx\`（只有帧生成需要） |

最终目录长这样：

```
<游戏目录>\
    game_scarlett_master.exe
    victory.exe
    bindings.ini
    play-author.ps1
    1920x1080_DLSS_质量.cmd
    1920x1080_DLSS_性能.cmd
    1920x1080_DLSS_超级性能.cmd
    1920x1080_DLSS_超级性能_无帧生成.cmd
    fidelityfx\*.dll
    nvidia-sdk\Streamline\bin\x64\*.dll
```

### 2. 先翻译着色器（**只做一次，别跳过**）

首次直接进游戏，会有几分钟黑屏 / 1–2 fps / CPU 满载 —— 那不是最终帧率，是几万个着色器在边跑边翻译。先预热一次：

```powershell
$env:VICTORY_HOST_WAVE = "32"
.\victory.exe shaders "<游戏目录>"
```

给**目录**而不是 `.exe`：给 exe 只会翻译 exe 里那十几个。i5-12450H 上约 3 分钟，`victory.exe` 每次更新后重做一次。

### 3. 设好 DLSS 预设（见本文最上面那条），双击一个启动脚本

不知道选哪个就从 `1920x1080_DLSS_性能.cmd` 开始。脚本会先打印摘要，其中一行是 `resolution: output 1920x1080, scene 960x540 (x0.5)`，以及 `frame gen: fsr3 2x`。

窗口出现后**先点一下游戏画面**（键盘只在游戏窗口位于前台时才被读取），然后每 1–2 秒按一次 Enter 或 Space，连按约十次、约 75 秒才进世界：菜单在淡入时会吞键，按一两次会停在菜单上，看起来像"没反应"。

---

## 怎么确认 DLSS 真的在工作

标题栏：`Americas | VIctory 8 fps 127.8 ms/frame 6250 draws/frame`；开了帧生成会变成 `6 fps (frame gen 12 fps) 168.5 ms/frame` —— **第一个数是渲染帧率，括号里是显示器看到的**。

日志（`VIctoryData\fork\logs\*.txt`）连看三行：

```
DLSS sizes: render [640x360] -> output [1920x1080]
DLSS per frame: 1.00 by DLSS, 0.00 failed per frame
FSR 3 frame generation: our swap chain is FidelityFX's frame interpolation swap chain
```

- 出现 `asked, not available` → Streamline 没装好，层回退到标题自己的 FSR，帧生成随之停用；
- 出现 `0xBAD00005` 或 `driver refused nearly every upscaling` → 就是本文开头那条没设对。

---

## 键位

`bindings.ini` 是纯文本，改完**重启游戏**才生效（提示图在启动时就定死了）。必须保持 ASCII 编码，用记事本存成 GBK 会让整套键鼠失效。

| 手柄 | 键盘 | 动作 |
|---|---|---|
| 右摇杆 | **鼠标移动** + **方向键** | 转视角（两者叠加；鼠标用 `Sensitivity`，方向键才用 `LookSpeed`） |
| LS（按左摇杆） | `Shift` | 冲刺 / 蹲伏 |
| A | `Space` / `Enter` | 跳跃 / 确认 |
| X | `E` | 动作 / 上下车 |
| B | `R` / `Backspace` | 返回 |
| Y | `F` | 特殊能力 |
| 十字键 | **小键盘 8/2/4/6**（NumLock 开） | 手机 / 电台 |
| LB / RB | `Tab` / `Q` | 武器轮盘 / 掩体 |
| RS（按右摇杆） | 鼠标中键 | 看后方 |
| Menu / View | `Esc` / `V` | 暂停 / 切换视角 |

小键盘的两种用法正好并存：**NumLock 关**时 8/2/4/6 发出的就是方向键，所以同一组键也能转视角；**NumLock 开**时它们才是独立数字键 0x68/0x62/0x64/0x66，对应十字键。

`LookSpeed = 1`（**只控制方向键**：0 关闭方向键推杆，1 等于推满右摇杆）。想放慢**方向键**转视角就往下调，例如 0.6 或 0.45；这不会改变鼠标力度。鼠标仍由 `Sensitivity = 0.135` 控制，保留原有平滑、惯性和满量程。未按方向键时，`LookSpeed` 取任何值都不影响鼠标。

---

## 自己编译

需要 Windows 10/11 x64、AVX2、支持 SM 6.6 与 mesh shader 的 D3D12 显卡、固定版本的 Rust 工具链（见 `rust-toolchain.toml`）、MSVC C++ 生成工具与 Windows SDK。

```powershell
cargo build --release --bin victory
# 可选：带诊断的版本
cargo build --profile diag --bin victory --features diagnostics
```

产物 `target\release\victory.exe`。

---

## 已知限制

- **1080p 内部渲染 / DLAA 不可用**：标题的 Series S 档位表把输出钉死在 1920×1080，`+0x2219650` 处有自检，启动器层改不了；强行改会让所有派生尺寸（MRT、HUD、交换链、窗口）一起错位。
- **DLSS Frame Generation 不可用**：Ampere 没有光流硬件。本分支用 FSR 3 插值替代，代价是输入延迟和快速转视角时的拖影。
- **帧生成先决条件**：必须由 DLSS 负责放大、`VICTORY_THIN=1`、`fidelityfx\` 两个 DLL 齐全，缺一个就静默退回普通呈现。
- **内存是真瓶颈**：16 GB 机器上进程吃到 12.4 GB，换页开销比任何代码优化都大。
- **HUD 提示只覆盖一部分**：静止的图标提示会被重画成键帽；菜单 / 教程 / 图例里的 Xbox 按键图是画面素材，改不了。
- 一个 `victory.exe` 只能跑一个实例；QuickEdit 选中控制台文字会挂起游戏。

---

## 参考的项目与出处

GPL-3.0-or-later，与上游 VIctory 一致，见 [LICENSE](LICENSE)。本仓库**不是**从零写的，绝大多数代码来自下面这些公开项目，本分支只在其上做低显存适配。

| 项目 | 与本仓库的关系 |
|---|---|
| [Marvisak/VIctory](https://github.com/Marvisak/VIctory) | 最上游，Xbox Series S 兼容层本体 |
| [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) | 本代码树的主要来源（`docs/FORKS.md` 里记作 `origin`），NVIDIA 侧修复与管线编译 |
| [ImTaneax/VIctory-RTX3050-4gb](https://github.com/ImTaneax/VIctory-RTX3050-4gb) | **直接基线**：4 GB 显存 / 16 GB 内存笔记本调优分支 |
| [snre-fluar/VIctory-RTX3050-laptop](https://github.com/snre-fluar/VIctory-RTX3050-laptop) | 3050 笔记本分支，纹理与帧生成的早期尝试 |
| **foxhound（v0.8.3）** | 并行拷贝与分片（`send.rs` 的 `RUNS_AT_A_TIME`、`land::each_under`、优先写回 mapped card buffer） |
| **DoubleGhosty/cool_fox** | 引擎基线：Series S 双平面 Compose UI、Wave32 修复、同步烘焙上传、驻留守卫 |
| **Dathinel** | 回读、卡侧计时、帧率箱、堆统计 |
| **TUFF** | 菜单 / 字体、间接批处理、双队列（双队列在本卡会复位，未采纳） |
| **mandy / miranda / asda / unified / revictory** | 公开分支，逐项参考（VRS、时间轴、内存层、overlay 等） |
| **Whiplash-NVIDIA** | 实机对照过（同场景中位 4.4 fps，本分支 9.3–9.5），未采纳其代码 |
| [fxceless/victory-fork](https://github.com/fxceless/victory-fork) | 早期分支，参考其结论 |

逐项清单（哪些拿了、哪些看过没拿、为什么）在上游的 `docs/FORKS.md`，本分支未改动这份记录。

本仓库自己做的部分：三档 DLSS 场景比例与可移植启动器、FSR 3 帧生成接线、纹理分帧预算折中、键鼠视角重映射（方向键推右摇杆）、HUD 键帽跟随绑定键、中文文档。逐项改动见 [docs/CHANGES-CN.md](docs/CHANGES-CN.md)。

上游 README 原文保留在 [docs/README-UPSTREAM-3050FORK.md](docs/README-UPSTREAM-3050FORK.md)。

---

## English (short version)

A 4 GB VRAM / 16 GB RAM laptop-tuned fork of [VIctory](https://github.com/Marvisak/VIctory). The scene renders at 640×360, 960×540 or 1280×720 and DLSS upscales it to 1920×1080, optionally with FSR 3 frame interpolation. No game files here — bring your own copy. A prebuilt `victory.exe` is attached to the [v1.0.1 release](https://github.com/TPXGSQ/VICTORY_fork_LOW-VRAM/releases/tag/v1.0.1) (SHA-256 `292e7f43…5b25f8a`), together with `bindings.ini` (`LookSpeed = 1`), `play-author.ps1` and six launchers.

**Before the first run:** NVIDIA Control Panel → Manage 3D settings → Program Settings → `victory.exe` → **DLSS model preset = "Use the 3D application setting"**, and every DLSS Override option **off**. An override loads NVIDIA's own Streamline plugins; NGX then demands a 1920×1080 render for every mode, each evaluation fails with `0xBAD00005`, and the picture goes black.

Copy `victory.exe`, `bindings.ini`, `play-author.ps1` and the `PLAY_*.cmd` from `launchers\` into your game folder, add the Streamline DLLs under `nvidia-sdk\Streamline\bin\x64\` and the two AMD FidelityFX DLLs under `fidelityfx\`, run `victory.exe shaders "<game folder>"` once, then launch.

Test machine: **Windows 10 22H2 (build 19045) x64, 16 GB RAM, GeForce RTX 3050 Laptop 4 GB** (8 GB more is not there to give: the process already holds 12.4 GB of the 16). Frame rate walking through the world: **5–12 fps native**, **8–24 fps as shown with FSR 3 frame generation** (24 at best, 8 at worst), and it can **drop to about 1 fps while large amounts of new data stream in** — that is the memory limit, not a bug.

Built on [Marvisak/VIctory](https://github.com/Marvisak/VIctory) via [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) and [ImTaneax/VIctory-RTX3050-4gb](https://github.com/ImTaneax/VIctory-RTX3050-4gb), with parts from snre-fluar, foxhound, DoubleGhosty/cool_fox, Dathinel, TUFF, mandy, miranda, asda, unified, revictory, fxceless and Whiplash-NVIDIA. See `docs/FORKS.md` for the per-file inventory.
