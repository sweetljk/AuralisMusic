# AuralisMusic 1.8.6

<img src="assets/logo.png" alt="AuralisMusic" width="168">

**作者**　[sweetljk](https://github.com/sweetljk)　·　[项目主页](https://github.com/sweetljk/AuralisMusic)　·　[GPL-3.0](LICENSE)

AuralisMusic 是用 Rust 编写的 Windows 桌面音乐播放器，支持本地音乐、多平台登录、逐字歌词、桌面浮窗和局域网一起听歌。

## 项目来源与致谢

本项目由 sweetljk 基于原作者 [Sorihiko](https://github.com/Sorihiko) 的 [DangoMusic](https://github.com/Sorihiko/DangoMusic) 1.8.0 改写，原项目采用 GPL-3.0。参考提交为 [`c3999de4c01fb627f91a1d5a9a23fdd5b17b661a`](https://github.com/Sorihiko/DangoMusic/commit/c3999de4c01fb627f91a1d5a9a23fdd5b17b661a)。

Adapted from Sorihiko/DangoMusic under GPL-3.0.

2026-12-27 更新。桌面版使用 AuralisMusic 名称和渐变紫蓝音波图标，独立实现 Windows 播放器、界面、音源客户端和浮窗。桌面版由 sweetljk 维护，与原项目独立发布。

## 第一次打开

在 Windows 10 或 11 x64 上双击 `dist\AuralisMusic.exe`。只需复制这一个文件。它使用 Windows 音频设备和系统显卡的 OpenGL 驱动，不需要安装 Java、游戏、Rust、WebView 或 FFmpeg。当前 EXE 没有代码签名。可用 `Get-FileHash .\dist\AuralisMusic.exe` 和 `dist\SHA256SUMS.txt` 核对文件。

- **本地音乐**　可以直接拖入文件或文件夹，或到「歌单 → 本地」使用文件选择器。支持 MP3、FLAC、WAV、Vorbis OGG、M4A 中的 AAC 与 ALAC、裸 AAC、AIFF 等常用格式。本地播放不需要登录。导入保存文件路径，移走源文件后需要重新导入。
- **歌词**　点击封面进入歌词页，点击某行可以跳到该时间。支持内嵌歌词和同名的 `.lrc`、`.yrc`、`.krc`、明文 `.qrc`。将 `歌名.tr.lrc` 或 `歌名.tlyric.lrc` 放在 `歌名.flac` 旁可附加译文。歌词支持 UTF-8、带 BOM 的 UTF-16 和 GBK。可在「设置 → 歌词」调整字号、时间偏移和桌面歌词。
- **驾驶舱歌词**　在「设置 → 歌词」向下滚动，在「桌面歌词」下方开启。默认靠右，可切换到左侧。歌词跟随播放器所在的显示器，保持置顶并允许鼠标穿透，可与桌面歌词同时显示。当前句居中放大，前后各显示最多三句。长句会换行，没有歌词时显示歌名和歌手。开启「歌词翻译」后，有译文的句子会在下方显示译文。
- **驾驶舱外观**　提供封面主色、自定义颜色、封面渐变、彩虹和极光。点色块可以输入十六进制色值、调节 RGB 或选择预设。文字染色默认 20%，降到 0% 时保留白字和彩色光晕。「玻璃字」在字形内使用 Windows 局部放大控件模拟折射，系统不支持时保留半透明字面和高光。「惯性」让歌词随鼠标移动略微偏移，停下后回到原位。这两项默认关闭。
- **在线音乐**　右上角切换网易云音乐、QQ 音乐或酷狗，再点「登录」，使用对应手机应用扫码确认。酷狗同时提供标准版与概念版入口。每个音源单独保存登录状态，切换音源后可以分别退出。公开搜索、推荐和排行榜可先浏览，播放在线歌曲需要连接自己的音乐库，实际曲目和音质由对应账号及平台决定。
- **播放与歌单**　右键歌曲可设为下一首或加入歌单。支持队列、播放历史、收藏、本地自建歌单、列表与封面墙、歌手和专辑页。音质、音量均衡和输出设备在播放设置中。选择「跟随系统默认设备」后，在 Windows 更换输出设备时，当前歌曲会保留进度和暂停状态，最小化播放器后也能跟随。切换过程中如果暂时没有可用输出，播放器会保留当前歌曲并重试。指定某个可用设备后，切换系统默认值不会改变它。播放栏可以打开均衡器及单曲变速、变调设置。
- **桌面显示**　桌面歌词只显示文字和贴合字形的阴影，背景完全透明。可在「设置 → 屏幕显示」开启歌曲卡片和灵动岛，分别调节玻璃透明度。支持背景模糊的 Windows 11 设备会实时柔化玻璃后面的画面。系统关闭透明效果或不支持背景模糊时，保留半透明底色和边缘高光。浮窗未锁定时可拖动，锁定后鼠标可穿透。可在设置里重置位置。「播放设置 → 显示其他播放器」默认关闭。开启后，播放器空闲时会读取 Windows 系统媒体会话，将歌名和歌手发给所选音源来匹配歌词。
- **一起听歌**　两台设备都运行 AuralisMusic 并接入同一局域网。新版邀请码以 `AuralisMusic1-` 开头，旧版房间需要重新创建。房主选择局域网地址并创建房间，将邀请码私下发给朋友。成员粘贴邀请码加入。可同步公开曲目、进度及暂停状态，房主可允许成员切歌。各人使用自己的音源权限，房间不转发音频或登录凭据，本地文件和私人云盘不参与共享。邀请码含连接信息，请只分享给受邀者。

## 默认快捷键

| 快捷键 | 功能 |
| --- | --- |
| 空格 | 播放或暂停 |
| Ctrl + ← / → | 上一首或下一首 |
| Ctrl + ↑ / ↓ | 音量增减 |
| Ctrl + L | 显示或隐藏桌面歌词 |
| Ctrl + F | 搜索 |
| Ctrl + O | 打开音乐文件 |
| Ctrl + Shift + O | 导入文件夹 |
| Alt + ← / Esc | 返回或关闭当前面板 |
| F5 | 刷新当前页面 |
| Ctrl + Alt + M | 显示播放器 |

「设置 → 快捷键」可修改播放控制等按键。全局快捷键默认关闭，启用后仅注册含 Ctrl 或 Alt 的可用组合，保留 Ctrl + F 给当前应用。

## 数据位置

默认使用 `%LOCALAPPDATA%\AuralisMusic`。`settings.json` 存放偏好，`window.json` 存放窗口大小，`device.json` 存放本机生成的设备标识，`library.json` 记录本地路径、播放队列、历史和最近搜索。`covers` 保存封面。各音源的会话用 Windows DPAPI 加密后写入独立的 `.dpapi` 文件，退出登录会删除该音源的会话文件。请勿公开个人数据目录。

旧版桌面用户如需迁移，请先关闭播放器。在同一 Windows 账户下，如果新目录尚未创建，可将 `%LOCALAPPDATA%\DangoMusicDesktop` 复制为 `%LOCALAPPDATA%\AuralisMusic`。已有新目录时请先备份，避免覆盖当前数据。使用 `--profile` 的用户可继续指定原路径。

可以从 PowerShell 指定另一份独立的数据目录，也可以把音乐文件或文件夹作为参数传入。

```powershell
.\dist\AuralisMusic.exe --profile "D:\AuralisMusicData" "E:\我的音乐"
```

## 移植范围和已知限制

- 保留原播放器的深色布局、粉色强调色、导航、封面墙和歌词页。窗口控件、字体渲染与浮窗适配了 Windows，细节会与原版有差异。3D 歌词入口仅保留注释，未引入游戏渲染、环境音效、人物跳舞或游戏联机代码。
- 原版的跨网络房间依赖外部服务。桌面版实现了独立的局域网协议，不能加入原版房间。自动化测试使用同机回环，尚未做跨实体设备的网络测试。
- 已验证三家平台的访客目录、专辑、歌手、封面和四个二维码入口。没有使用私人账号扫码，登录后的云端歌单操作、会员权限和在线播放仍需账号实测。QQ 音乐完整搜索有时不可用，此时会明确显示「搜索建议」，条目可能较少。QQ 音乐的红心歌曲请在官方客户端管理。
- 线上服务的接口、网络和账号策略可能变化。若二维码过期可重新打开登录窗口。无声时先检查播放栏的静音和输出设备，浮窗位置异常时在设置中重置。

## 从源码构建

使用 PowerShell 7 和 Windows x64 Rust 工具链。本次测试使用 Rust 1.100.1 的 `x86_64-pc-windows-gnu` 工具链及 MinGW-w64，需能从 PATH 找到 `gcc.exe` 和 `windres.exe`。执行检查还需 Rust 的 rustfmt 和 Clippy 组件。若安装了多个工具链，先给项目选择对应的 GNU 工具链。首次构建需要联网获取 `Cargo.lock` 锁定的依赖。

```powershell
.\build.ps1 -Check -Pack
```

可用 `-MingwBin 'D:\mingw64\bin'` 指定编译工具目录。原工作目录若已有 `.tools`，脚本会优先读取其中的本地工具及 `build.json` 配置。依赖已缓存时可执行 `.\build.ps1 -Offline -Check -Pack`。脚本只在构建进程中调整环境，退出后还原。只编译时也可直接运行 `cargo build --release --locked`，输出在 `target\release`。

| 构建参数 | 行为 |
| --- | --- |
| `-TargetDir 'D:\AuralisMusicBuild'` | 指定编译缓存位置。某些 MinGW 版本无法链接中文路径，源码路径含非 ASCII 字符时脚本默认把中间文件放进临时目录。也可以主动指定纯英文目录，最终产物仍在项目的 `dist` 中 |
| `-Check` | 检查格式、运行 Clippy 和常规单元测试 |
| `-Pack` | 将 `AuralisMusic.exe`、`AuralisMusic-source.zip` 和 `SHA256SUMS.txt` 放进 `dist`，源码包排除用户数据、工具链、测试产物及构建缓存 |
| `-Smoke` | 用全零 PCM 测试 Windows 音频输出，把 EXE 单独复制到隔离目录，验证最小化、自动切歌、保存和退出 |
| `-Ffmpeg '路径\ffmpeg.exe'` | 另用本地 FFmpeg 把静音样本转为九组文件，验证时长、解码和双向跳转。仅用于测试 |
| `-ScreenTest` | 运行隔离的调试版，测试中英文界面、项目链接、复制按钮、四个浮窗的透明度，以及驾驶舱歌词的左右停靠、配色、玻璃字、译文、长句和最小化显示，截图和检查记录放到 `qa\run-*\ui`。需要桌面会话、可用音频设备和访客目录联网访问 |
| `-ProviderTest` | 联网测试公开目录、封面和登录二维码。二维码数据用后丢弃，不执行扫码登录 |
| `-Offline` | 只限制 Cargo 下载。显式启用联网检查时播放器仍会请求音乐平台 |

在有两个或更多可用输出设备的 Windows 电脑上，可单独运行 `cargo test --locked windows_output_routing -- --ignored --nocapture --test-threads=1`。该测试在进程内模拟默认输出变化，通过真实 WASAPI 音频会话核对设备切换、暂停、重连和固定设备行为，输出为静音，保留系统默认设置。

界面测试使用自己的无声样本和测试数据，不读取正常用户配置。`--smoke` 入口仅在调试版生效。编译资源脚本还提供 MSVC 路径，需要 Windows SDK 的 `rc.exe`，本次验证使用 GNU 构建。

## 源码与许可

`src/ui` 为原生界面、浮窗与快捷键，`src/client` 管理播放和音乐库，`src/audio` 负责解码与音频处理，`src/provider` 实现平台适配，`src/party` 包含局域网房间。`src/lyrics.rs`、`src/store.rs`、`src/system_media.rs` 分别处理歌词、本地数据与系统媒体会话。

AuralisMusic 采用 GPL-3.0，完整许可见 [LICENSE](LICENSE)。随附 Inter 字体的许可见 [Inter-LICENSE.txt](assets/fonts/Inter-LICENSE.txt)，依赖清单及随附许可见 [THIRD-PARTY.txt](THIRD-PARTY.txt)。依赖变化时，使用已缓存的锁定依赖运行 `scripts\notices.ps1` 更新清单。以上文本也可在「设置 → 通用 → 查看许可」中阅读。
