# DLSS 模型预设必须设为「使用 3D 应用程序设置」

这是本项目**唯一的硬性前置条件**。不设对，游戏一定黑屏，日志里满是 `0xBAD00005`。

## 怎么设

### NVIDIA App（新版驱动，2024 之后）

1. NVIDIA App → **图形**（Graphics）
2. 选中 `victory.exe`（没有就点「添加程序」手动指到它）
3. 找到 **DLSS 模型预设 / DLSS Override - Model Presets**
4. 设为 **使用 3D 应用程序设置**（英文 UI：*Use the 3D application setting*）
5. 同一页里凡是带 **DLSS Override** 字样的开关（超分辨率、帧生成、光线重建……），**全部关闭 / 不使用覆盖**

### NVIDIA 控制面板（旧版）

1. **管理 3D 设置** → **程序设置** → 选 `victory.exe`
2. **DLSS 模型预设**（有些驱动版本写成「DLSS 功能 → 模型预设」）→ **使用 3D 应用程序设置**
3. 同一列表里的 **DLSS 覆盖** 相关项一律关闭

> 全局设置里也建议一并设为「使用 3D 应用程序设置」，避免某个程序设置项漏掉。

## 为什么这一条是硬性的

开启覆盖后，NVIDIA App 会替换成自己的 Streamline 插件（日志里那条 `Could not find version matching for plugin: dlss_override_0` 就是它在说话）。后果是：

| 环节 | 正常 | 开了覆盖 |
|---|---|---|
| `slDLSSGetOptimalSettings` 报的最优渲染尺寸 | 与场景一致（如 960×540） | 六个档位**全部**报 1920×1080 |
| NGX 建特征时的尺寸校验 | 通过 | 与我们的输入不符 → `NVSDK_NGX_Result_FAIL_InvalidParameter` = `0xBAD00005` |
| 层的行为 | `DLSS per frame: 1.00 by DLSS, 0.00 failed` | 连续几十次失败后打印 `driver refused nearly every upscaling`，关掉 DLSS |
| 画面 | 正常 | **世界全黑，菜单正常** |

这条是插件内部行为，改本项目源码绕不过去。也验证过：直接改 `ngxdlssoverridestate.json` 把 `stateMaskSR/FG` 清零**无效**（驱动侧已注册，尺寸表不变）—— 必须在面板/App 里关。

## 怎么确认已生效

跑起来后看日志（`VIctoryData\fork\logs\last-console-*.txt`）：

```
upscaling      DLSS on ... scene at the quality scale (0.6666667)
DLSS sizes:    render [1280x720] -> output [1920x1080]
DLSS per frame: 1.00 by DLSS, 0.00 failed per frame
```

`failed` 必须是 `0.00`。只要出现下面任何一条，就是预设没设对：

- `NGX evaluate feature failed 0xbad00005`
- `DLSS: the driver refused nearly every upscaling`
- `Could not find version matching for plugin: dlss_override_0`

## 顺带说明：能用的缩放比例

本机 NGX（SDK 2.14.16，RTX 3050）在 1920×1080 输出下只接受：

| 比例 | 场景尺寸 | DLSS 预设名 | 本项目脚本 |
|---|---|---|---|
| 1/3 ≈ 0.3333 | 640×360 | ultra performance | `1920x1080_DLSS_超级性能.cmd` |
| 0.5 | 960×540 | performance | `1920x1080_DLSS_性能.cmd` |
| 2/3 ≈ 0.6667 | 1280×720 | quality | `1920x1080_DLSS_质量.cmd` |

**不要**写 0.45、0.58 之类的中间值：0.58 对应 1114×626，不是 8 的倍数；中间比例 NGX 每次评估都返回 `0xBAD00005`，画面直接黑。`balanced` 这个名字在本机就是这样不可用的。
