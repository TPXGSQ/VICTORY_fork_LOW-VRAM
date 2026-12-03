# 相对上游的改动

基线：[ImTaneax/VIctory-RTX3050-4gb](https://github.com/ImTaneax/VIctory-RTX3050-4gb)（其上游为 [Marvisak/VIctory](https://github.com/Marvisak/VIctory)）。
下面只列本分支**自己**动过的东西；上游分支已有的调优（`defaults.rs` 的 70 项默认值、纹理槽保留、描述符锁、并行落盘等）一律保留，未重写。

所有改动都在 RTX 3050 Laptop 4 GB / i5-12450H / 16 GB 上实机验证。

---

## 1. 三档场景比例 + 启动器（`launchers/play-author.ps1`）

上游启动器在 4 GB 卡上默认 `-RenderScale 0.5` 走标题自带放大器。本分支把「输出尺寸」和「场景尺寸」彻底分开：

| 改动 | 说明 |
|---|---|
| `-Output WxH` | 新增参数，输出/交换链尺寸，默认 `1920x1080` |
| `-RenderScale` 按路径分流 | 走标题自带放大器时 `>= 0.95` 会兜底到 `0.6667`；走 DLSS / FidelityFX 时映射成 DLSS 档位（`1.0`→dlaa、`0.6667`→quality、`0.5`→performance、`0.3333`→ultraperformance） |
| 默认比例 | `0.5` → **`0.6667`**（1280×720，1080p 输出里清晰度的甜点） |
| 横幅 | 打印 `resolution: output 1920x1080, scene 1280x720 (x0.6667)`、`texture stage: ...`、`frame gen: ...` |
| DLSS 路径禁止写 `VICTORY_RENDER_SCALE` | 关键修正：DLSS 开启时同时留着低显存表的 `0.5`，loader 会拒绝自己的补丁（`unexpected upscaler scale`），静默退回标题放大器按 0.5 跑 —— 这就是早期「DLSS 测出来其实是 960×540」的原因。现在 DLSS/FSR 路径直接把这变量删掉，场景尺寸交给 preset |
| Streamline 定位（可移植） | 依次找 `$env:STREAMLINE_DIR` → `.\nvidia-sdk\Streamline\bin\x64` → `..\nvidia-sdk\...` → `C:\Program Files\NVIDIA Corporation\Streamline\bin\x64`，找到 `sl.interposer.dll` 就用 |
| FSR 帧生成倍数 | `VICTORY_FSR_FRAMEGEN=1` 且 `VICTORY_FRAMEGEN_X=0` 时把 X 提到 `2`（见下节） |

## 2. FSR 3 帧生成接线（`launchers/1920x1080_DLSS_*.cmd`）

3050 是 Ampere，**没有** DLSS Frame Generation 需要的光流硬件：`VICTORY_FRAMEGEN=1` 在这张卡上只写一条 warning。项目自带的替代路径是 AMD FSR 3 帧插值：

```bat
set "VICTORY_EXP_FSR_FRAMEGEN=1"
set "VICTORY_EXP_FRAMEGEN_X=2"
```

前置条件四条，缺一条就静默退回普通呈现：

1. 由 DLSS 负责放大（`VICTORY_EXP_DLSS=1`）
2. `VICTORY_THIN=1`（启动器表里本来就有）
3. `fidelityfx\amd_fidelityfx_loader_dx12.dll` + `amd_fidelityfx_framegeneration_dx12.dll`
4. 不是标题自带放大器路径

**踩过的坑**：`VICTORY_FRAMEGEN_X` 在启动器表里写死为 `0`，而源码里 `0` 的语义是「已就绪、等 F1 菜单来开」——`fsr.rs` 的 `before_present` 读到 0 就不建帧生成 context，然后从 `else` 分支**静默 return**，一行日志都不打。表现是横幅说 `FRAME GEN: AMD FSR 3 (CHOSEN IN F1)`、交换链也确实换成了 FidelityFX 的，但标题栏没有 `(frame gen ...)`。现在启动器和脚本都显式写 2。

## 3. 纹理分帧预算（`VICTORY_TEXTURE_STAGE_MB/MS`）

```powershell
$settings.VICTORY_TEXTURE_STAGE_MB = '192'
$settings.VICTORY_TEXTURE_STAGE_MS = '250'
```

上游是 `256 / 500`。中间试过 `96 / 32`（想靠压预算削长帧），**实测更差**：仍有单帧 252.6 MB，平均 7.3 fps，还多出 211 ms 的长帧。已回退，最终取 192/250 这个折中。**这个旋钮别再往下压。**

进世界那几秒的 200–1800 ms 长帧不是这个预算造成的，压它只会把长帧换成更多中长帧。

## 4. 键鼠视角重映射（`crates/victory-hle/src/modules/mnk.rs`）

上游的轴表只有 6 项：`LT / RT / 左摇杆四向`。右摇杆由鼠标位移直接赋值，`bindings.ini` 根本够不到它。所以「方向键转视角」是新增功能，不是重映射：

| 改动 | 说明 |
|---|---|
| `AXES` 6 → 10 | 加 `LookLeft / LookRight / LookDown / LookUp` |
| `LOOK_SPEED` | 新常量 0.6；`bindings.ini` 的 `LookSpeed` 可覆盖（0 关、1 等于推满摇杆） |
| `right_x / right_y` | 由 `m.stick[0..1]` 改为 `(鼠标 + 键推).clamp(-1, 1)`，**两者叠加**：按住方向键的同时鼠标照常转 |
| `prompt_keys()` / `bound_controls()` | 轴表扩到 10，让 HUD 提示能显示方向键键帽 |
| 单元测试 | 右摇杆不再断言为 `None`（现在是「未绑键的鼠标」），新增 `look_keys_parse_and_add_up_with_the_mouse` |

## 5. HUD 键帽（`crates/victory-game/src/prompts.rs`）

| 改动 | 说明 |
|---|---|
| `label_for()` | 先看该控制有没有绑键，有就显示键帽；**只有没绑键时**右摇杆才回落到「鼠标」两个字 |
| 小键盘键帽 | 新增 `0x60..=0x69` → `小0`…`小9`，因为小键盘数字和主键盘数字是两套虚拟键码，不区分就分不清「小键盘 8」和「字母上排的 8」 |

覆盖范围有边界：只对**静止单帧**的提示图标生效（`still_shapes()` 只认 `frame == 0`）；形状被多个图标共用、或标签里有一个字在游戏字体里没字形的，整个图标退回手柄图（不会画半截）。菜单 / 教程 / 图例里的 Xbox 按键图属于画面素材，改不了。

## 6. 键位表（`bindings.ini`）

```ini
LookUp = Up          LookDown = Down       LookLeft = Left      LookRight = Right
DpadUp = 0x68        DpadDown = 0x62       DpadLeft = 0x64      DpadRight = 0x66
LS = Shift
A = Space, Enter
X = E
LookSpeed = 1
```

`X` 从 `Space` 让到 `E`：跳跃占 `Space` 之后，`X` 再留着 `Space` 会让一次按键同时触发 A 和 X。
文件必须保持 **ASCII**，存成 GBK 会让整套键鼠被关掉（日志出现 `Mouse and keyboard disabled`）。

## 7. 可移植启动脚本（`launchers/`）

上游脚本把游戏路径写死成作者本机的 `D:\GTA6\...`。这里改成：

- 默认 `<脚本目录>\game_scarlett_master.exe`，也可以把游戏 exe **拖到 .cmd 上**；
- 缓存 / 数据 / 日志默认落在 `<游戏目录>\VIctoryData\fork\`，可用 `VICTORY_CACHE_DIR` / `VICTORY_DATA_DIR` 覆盖；
- 单实例检查、失败时明确报错而不是闪退。

## 8. 文档

- `README.md`：中文为主，DLSS 预设这条放在最前面当硬性前置条件；
- `docs/DLSS-MODEL-PRESET.md`：为什么必须关覆盖、怎么确认生效、能用哪些比例；
- `docs/README-UPSTREAM-3050FORK.md`：上游 README 原文，保留致谢与构建说明。

---

## 9. 30 帧上限解除（`apps/victory/src/frame_rate.rs`、`crates/victory-gpu/src/frame.rs`）

移植自 TrustNo1/Darner 的 `crates/darner-loader/src/frame_rate.rs`，改成"改镜像字节"（和 `heap_budget` 同路），映射前完成，不需要 `VirtualProtect`。

| 站点（RVA） | 长度 | 替换 |
|---|---|---|
| `+0x1e0fc62` | 56 B | `mov eax,[rdi+210h]` → `mov eax,rate; nop` |
| `+0x224359a` | 58 B | `mov eax,[rsi+210h]` → `mov eax,rate; nop` |
| `+0x2241fdb` | 25 B | `cmp dword [rax+210h],0` → `mov eax,rate; jmp+13` |

三处都要先对上 BLAKE3 才写，任一处不符则全部不改，并让 `victory-gpu` 的帧钟继续用标题的 interval（`decline_coupled_interval`）。

开关：`VICTORY_FRAME_INTERVAL_MS` / `_US`（0 = 无上限，16 = 60 fps）、`VICTORY_TITLE_FPS`（`off` = 不动标题）。实测菜单 30 → 192–196 fps，世界内不变（5.0 对 4.9），因为瓶颈是 GPU 不是节拍。

## 没做成 / 别再试的方向

| 方向 | 结论 |
|---|---|
| 1080p 内部渲染、DLAA | 标题 Series S 档位表把输出钉死 1920×1080，`+0x2219650` 有自检；改了会让 MRT / HUD / 交换链 / 窗口一起错位 |
| 改 `ngxdlssoverridestate.json` 关覆盖 | 无效，驱动侧已注册，尺寸表不变。只能在面板/App 里关 |
| 纹理预算压到 32 ms / 96 MB | 更差，见 §3 |
| 提高并行度（`VICTORY_UNDER_THREADS=12`） | 7.4 fps，波动大于收益 |
| 换更大的目标分辨率（1440p/4K） | 每帧字节按面积涨，只更慢；屏幕只有 1080p |
| 缩小目标到 1600×900 | 拷回降 30%，但最后是 DWM 把 900p 拉到 1080p，比 720p→1080p 的时态放大更糊 |

真瓶颈是内存：进程工作集 12.3–12.4 GB / 16 GB，系统可用低到 131–307 MB，Pages/sec 峰值 20 万 —— 每帧 5 MB 的回写要 18–32 ms 是在等页面换入。
