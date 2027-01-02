<p align="center">
  <img src="assets/logo.png" width="128" alt="AuralisMusic 紫蓝音波图标">
</p>
<h1 align="center">AuralisMusic</h1>
<p align="center">用 Rust 编写的跨平台桌面音乐播放器，支持 Windows、Linux 和 macOS（测试版）。</p>
<p align="center">本地播放 · 多音源扫码登录 · 逐字歌词 · 驾驶舱歌词 · 局域网一起听歌</p>
<p align="center">
  <a href="#下载"><strong>下载安装包</strong></a> ·
  <a href="https://github.com/sweetljk/AuralisMusic/releases/tag/v1.8.8">1.8.8 更新说明</a> ·
  <a href="#使用播放器">使用指南</a> ·
  <a href="#默认快捷键">快捷键</a> ·
  <a href="#从源码构建">源码构建</a>　·　
  <a href="LICENSE">GPL-3.0</a>
</p>

## 下载

三个平台均可在「设置 → 通用」切换经典黑与液态玻璃主题。macOS 测试版提供通用安装包，适用于 Apple 芯片和 Intel Mac。

| 平台 | 1.8.8 安装包 | 启动方式 |
| --- | --- | --- |
| Windows 10 / 11 x64 | [AuralisMusic.exe](https://github.com/sweetljk/AuralisMusic/releases/download/v1.8.8/AuralisMusic.exe) | 双击运行，免安装 |
| Linux · Debian / Ubuntu amd64 | [下载 deb](https://github.com/sweetljk/AuralisMusic/releases/download/v1.8.8/auralismusic_1.8.8_amd64.deb) | 安装后从应用菜单启动 |
| Linux x86_64 | [下载 AppImage](https://github.com/sweetljk/AuralisMusic/releases/download/v1.8.8/AuralisMusic-1.8.8-x86_64.AppImage) | 添加执行权限后运行 |
| macOS 12 及以上（测试版） | [下载 DMG](https://github.com/sweetljk/AuralisMusic/releases/download/v1.8.8/AuralisMusic-1.8.8-macos-universal.dmg) · [下载 ZIP](https://github.com/sweetljk/AuralisMusic/releases/download/v1.8.8/AuralisMusic-1.8.8-macos-universal.zip) | 将应用拖到“应用程序”，详见 [Mac 安装说明](#macos) |

Linux 早期 1.8.8 版本的用户可重新下载 AppImage 或重装 deb，获取液态玻璃主题以及中文显示和音频修复。

首次使用可以直接拖入本地音乐文件夹，无需登录。在线音乐支持网易云音乐、QQ 音乐和酷狗音乐，可分别扫码登录。

## 界面一览

![经典黑主题下的推荐歌单和底部播放栏](assets/screenshots/discover.png)

| 封面墙 | 排行榜 |
| :---: | :---: |
| ![在搜索结果中翻看专辑封面](assets/screenshots/covers.png) | ![按榜单浏览热门歌曲和新歌](assets/screenshots/chart.png) |
| **十段均衡器** | **液态玻璃 · Windows** |
| ![在播放页调节各频段增益或选择音效预设](assets/screenshots/eq.png) | ![通用设置中的液态玻璃主题与半透明播放栏](assets/screenshots/glass.png) |

- **跟着歌词听**　点击封面打开逐字歌词，点击歌词跳到对应位置。切换到其他窗口时，可以让歌词留在桌面或贴在屏幕一侧。
- **调节声音**　为单曲设置速度和音调，选择均衡器预设，或让播放器自动跟随系统输出设备。
- **和朋友一起听**　在同一局域网创建房间，分享邀请码，同步播放进度、暂停和切歌。

## 第一次打开

### 界面主题

三个平台都可在「设置 → 通用 → 界面 → 主题」中切换「经典黑」和「液态玻璃」。尚未选择过主题时默认显示经典黑。选中主题后立即生效，重启后保持上次选择。英文界面对应 **Settings → General → Interface → Theme**。

液态玻璃会在播放页、歌词、歌单、设置和菜单中显示半透明面板与随鼠标变化的边缘高光。歌曲卡片和灵动岛沿用各自的透明度，桌面歌词继续保持无底色。菜单在支持的显卡上会单独柔化下层内容。

### Windows x64

在 Windows 10 或 11 x64 上双击下载的 `AuralisMusic.exe`。只需复制这一个文件。它使用 Windows 音频设备和系统显卡的 OpenGL 驱动，不需要安装 Java、游戏、Rust、WebView 或 FFmpeg。当前 EXE 没有代码签名。可用 `Get-FileHash .\AuralisMusic.exe` 和发布页的 `SHA256SUMS.txt` 核对文件。

在 Windows 11 上优先使用系统背景画刷，Windows 10 上自动尝试兼容模糊。若系统关闭了「透明效果」或不提供模糊，主窗口仍使用半透明底色，可以看到后面的桌面和窗口。文字、封面和按钮的清晰度不受背景透明度影响。系统开启高对比度时使用实色背景。

如果某些显卡驱动下模糊显示异常，可在启动前将当前进程的环境变量 `AURALIS_BACKDROP` 设为 `transparent`，只保留半透明。设为 `legacy` 可单独测试兼容模糊，默认自动选择。

### macOS

构建目标为 **macOS 12 或更高版本**。Apple 芯片和 Intel Mac 使用同一份 Universal 安装包。

1. 打开 `AuralisMusic-1.8.8-macos-universal.dmg`，将 **AuralisMusic** 拖入 **Applications（应用程序）**。也可以解压同名 ZIP，把完整的 `AuralisMusic.app` 移入“应用程序”。
2. 从“应用程序”启动。第一次测试可以拖入自己的音频文件，在「设置 → 播放设置」里切换输出，在「设置 → 通用」里切换主题。
3. 播放由 CoreAudio 输出。选择「跟随系统默认设备」时会跟随系统切换。固定设备在播放中断开时，应用会保留进度并等待设备回来。若启动播放时上次保存的设备已不在列表中，会暂时使用默认输出。

Mac 测试版使用临时签名，未经 Apple Developer ID 签名和公证。若系统提示无法验证开发者，请先核对来源和校验文件，再参考 [Apple 关于打开未知开发者 App 的说明](https://support.apple.com/zh-cn/guide/mac-help/mh40616/mac)。无需更改全局安全设置。

| 功能 | Mac 版操作 |
| --- | --- |
| 液态玻璃 | 在「设置 → 通用」选择「液态玻璃」，背景透明度默认 58%，可调至 25%～80%。默认能看清窗口后方的内容，打开「系统模糊」可柔化主窗口、歌曲卡片和灵动岛后面的画面。系统开启「降低透明度」时主窗口使用不透明底色，开启「增强对比度」时透明度最高为 35% |
| 图标 | Finder 和 Dock 使用透明底的紫蓝音波。安装时请复制整个应用，ZIP 建议使用 macOS 自带的归档实用工具解压，保留 Finder 自定义图标。选中图标时系统仍会显示选中高亮 |
| 桌面显示 | 桌面歌词和驾驶舱歌词保留透明底，歌曲卡片、灵动岛有独立的玻璃背景。位置按显示器可用区域计算，避开 Dock 与菜单栏 |
| 其他播放器 | 该选项默认关闭。开启后只查询正在运行的“音乐”和 Spotify，可能出现「自动化」授权提示。拒绝授权后仍可使用本地播放 |
| 登录与房间 | 登录状态由 macOS 钥匙串保存。「一起听歌」使用局域网，系统可能要求允许本地网络访问 |

[Mac 配套源码](https://github.com/sweetljk/AuralisMusic/releases/download/v1.8.8/AuralisMusic-1.8.8-macos-source.tar.gz) 对应提交 [a943ad3](https://github.com/sweetljk/AuralisMusic/commit/a943ad32839103813f6d8ca78aa9ceeb52827bc6)。在下载目录运行 `shasum -a 256 AuralisMusic-1.8.8-macos-universal.dmg`，与 [SHA256SUMS-macos.txt](https://github.com/sweetljk/AuralisMusic/releases/download/v1.8.8/SHA256SUMS-macos.txt) 中对应文件的值核对。使用 ZIP 时将文件名后缀改为 `.zip`。

此版在 Windows 与 WSL 上交叉编译。已完成双架构编译、安装包校验和模拟环境下的界面检查，尚未完成 Mac 实机复测。

### Linux x86_64

在 **设置 → 通用 → 界面 → 主题** 中选择「液态玻璃」。下图是 Linux 1.8.8 在 KDE 的 KWin 合成器上运行的效果。

![Linux 版的液态玻璃主题，窗口后面的桌面图案经过模糊，面板和播放栏保持半透明](assets/screenshots/linux-glass.png)

- **背景模糊**　X11 和 XWayland 下，播放器会向兼容的合成器发送圆角模糊区域。原生 Wayland 下优先使用标准背景效果协议（`ext-background-effect-v1`），也支持 KDE 的模糊协议。实际效果取决于桌面合成器及其设置。在 KDE 中可检查「桌面特效」中的模糊选项。
- **兼容显示**　桌面仅支持透明时，播放器会加深半透明底色。X11 未运行合成器或窗口缺少透明通道时，使用不透明渐变。遇到驱动显示异常时，可用 `AURALIS_BACKDROP=transparent auralismusic` 跳过主窗口的模糊请求，或用 `AURALIS_BACKDROP=opaque auralismusic` 让主窗口使用不透明底色。
- **同版本更新**　已安装旧版 1.8.8 时，请退出播放器。AppImage 用户直接替换文件并重新赋予执行权限，deb 用户在新包所在目录运行 `sudo dpkg -i ./auralismusic_1.8.8_amd64.deb`。原配置会保留。

两个包均需要 glibc 2.35 或更高版本，共用同一份用户数据，任选一种即可。已保留中文备用字体和 PulseAudio、PipeWire 播放连续性修复。

**Debian / Ubuntu**　进入安装包所在目录执行以下命令。安装后可在应用菜单搜索 AuralisMusic，也可在文件管理器的「打开方式」中选择它。

```sh
sudo apt install ./auralismusic_1.8.8_amd64.deb
auralismusic
```

**AppImage**　将文件保存到允许执行程序的本地目录，以普通用户身份运行。

```sh
chmod +x AuralisMusic-1.8.8-x86_64.AppImage
./AuralisMusic-1.8.8-x86_64.AppImage
```

如果双击后打开了文本编辑器并显示乱码，请在终端中执行上面两行命令。如果系统无法挂载 FUSE，可执行 `./AuralisMusic-1.8.8-x86_64.AppImage --appimage-extract-and-run`。AppImage 仍使用系统提供的 OpenGL、D-Bus、ALSA、libpulse 和桌面环境。播放器优先使用系统中文字体，缺字或没有安装 Fontconfig 时可使用内置的 Auralis Han。系统文件选择器需要 `xdg-desktop-portal` 和匹配当前桌面的后端。

`auralismusic --version` 可查看版本。使用 `auralismusic --profile "$HOME/音乐配置" "$HOME/Music"` 可以指定独立配置和导入目录。AppImage 也接受相同参数。从 [1.8.8 发布页](https://github.com/sweetljk/AuralisMusic/releases/tag/v1.8.8) 下载两个 Linux 安装包、[配套源码](https://github.com/sweetljk/AuralisMusic/releases/download/v1.8.8/AuralisMusic-1.8.8-source.tar.gz) 和 [Linux 校验清单](https://github.com/sweetljk/AuralisMusic/releases/download/v1.8.8/SHA256SUMS-linux.txt) 后，在同一目录运行 `sha256sum -c SHA256SUMS-linux.txt`。GitHub 自动生成的 Source code 对应最初的 Windows 发布标签。

| 功能 | Linux 支持情况 |
| --- | --- |
| 音频 | 使用 PulseAudio 或 PipeWire 的 `pipewire-pulse` 服务。可以跟随默认输出或固定设备，播放中断开固定设备时保留进度并等待重连。没有音频服务时尝试 ALSA，设备切换行为取决于本机的 ALSA 配置。 |
| 浮窗 | 优先使用 X11 或 XWayland。支持桌面歌词、驾驶舱歌词、灵动岛、歌曲卡片、鼠标穿透和置顶。背景模糊取决于桌面合成器。玻璃字使用半透明字面与高光，不采集桌面画面。未运行合成器时，使用 X Shape 裁出文字和圆角轮廓。 |
| Wayland | 只有原生 Wayland 时可用主播放器和窗口内快捷键。屏幕定位、独立浮窗、置顶、全局快捷键需要 X11 或 XWayland，具体表现受窗口管理器限制。可用 `AURALIS_BACKEND=wayland auralismusic` 强制原生启动，或在 X11 可用时设置 `AURALIS_BACKEND=x11`。 |
| 系统媒体 | 通过会话 D-Bus 跟随支持 MPRIS 的其他播放器，可读取进度并发送播放、暂停、切歌和定位请求。默认关闭。 |
| 登录 | 使用桌面的 Secret Service 保存登录凭据，例如 GNOME Keyring。没有可用钥匙环时，扫码登录只在当前进程有效。 |

## 使用播放器

- **本地音乐**　可以直接拖入文件或文件夹，或到「歌单 → 本地」使用文件选择器。支持 MP3、FLAC、WAV、Vorbis OGG、M4A 中的 AAC 与 ALAC、裸 AAC、AIFF 等常用格式。本地播放不需要登录。导入保存文件路径，移走源文件后需要重新导入。
- **歌词**　点击封面进入歌词页，点击某行可以跳到该时间。支持内嵌歌词和同名的 `.lrc`、`.yrc`、`.krc`、明文 `.qrc`。将 `歌名.tr.lrc` 或 `歌名.tlyric.lrc` 放在 `歌名.flac` 旁可附加译文。歌词支持 UTF-8、带 BOM 的 UTF-16 和 GBK。可在「设置 → 歌词」调整字号、时间偏移和桌面歌词。
- **驾驶舱歌词**　在「设置 → 歌词」向下滚动，在「桌面歌词」下方开启。默认靠右，可切换到左侧。歌词跟随播放器所在的显示器，保持置顶并允许鼠标穿透，可与桌面歌词同时显示。当前句居中放大，前后各显示最多三句。长句会换行，没有歌词时显示歌名和歌手。开启「歌词翻译」后，有译文的句子会在下方显示译文。
- **驾驶舱外观**　提供封面主色、自定义颜色、封面渐变、彩虹和极光。点色块可以输入十六进制色值、调节 RGB 或选择预设。文字染色默认 20%，降到 0% 时保留白字和彩色光晕。「玻璃字」在字形内使用 Windows 局部放大控件模拟折射，系统不支持时保留半透明字面和高光。「惯性」让歌词随鼠标移动略微偏移，停下后回到原位。这两项默认关闭。
- **在线音乐**　右上角切换网易云音乐、QQ 音乐或酷狗，再点「登录」，使用对应手机应用扫码确认。酷狗同时提供标准版与概念版入口。每个音源单独保存登录状态，切换音源后可以分别退出。公开搜索、推荐和排行榜可先浏览，播放在线歌曲需要连接自己的音乐库，实际曲目和音质由对应账号及平台决定。
- **播放与歌单**　右键歌曲可设为下一首或加入歌单。支持队列、播放历史、收藏、本地自建歌单、列表与封面墙、歌手和专辑页。音质、音量均衡和输出设备在播放设置中。选择「跟随系统默认设备」后，在 Windows、macOS、PulseAudio 或 PipeWire 中更换默认输出设备时，当前歌曲会保留进度和暂停状态，最小化播放器后也能跟随。切换过程中如果暂时没有可用输出，播放器会保留当前歌曲并重试。指定某个可用设备后，切换系统默认值不会改变它。播放栏可以打开均衡器及单曲变速、变调设置。
- **桌面显示**　桌面歌词只显示文字和贴合字形的阴影，背景完全透明。可在「设置 → 屏幕显示」开启歌曲卡片和灵动岛，分别调节玻璃透明度。支持背景模糊的 Windows 11 设备会实时柔化玻璃后面的画面。系统关闭透明效果或不支持背景模糊时，保留半透明底色和边缘高光。浮窗未锁定时可拖动，锁定后鼠标可穿透。可在设置里重置位置。「播放设置 → 显示其他播放器」默认关闭。开启后，播放器空闲时会读取 Windows 系统媒体会话、Linux 的 MPRIS 信息或 macOS 上的“音乐”与 Spotify 曲目信息，将歌名和歌手发给所选音源来匹配歌词。
- **一起听歌**　两台设备都运行 AuralisMusic 并接入同一局域网。新版邀请码以 `AuralisMusic1-` 开头，旧版房间需要重新创建。房主选择局域网地址并创建房间，将邀请码私下发给朋友。成员粘贴邀请码加入。可同步公开曲目、进度及暂停状态，房主可允许成员切歌。各人使用自己的音源权限，房间不转发音频或登录凭据，本地文件和私人云盘不参与共享。邀请码含连接信息，请只分享给受邀者。

## 默认快捷键

| 功能 | Windows / Linux | macOS |
| --- | --- | --- |
| 播放或暂停 | 空格 | 空格 |
| 上一首或下一首 | Ctrl + ← / → | ⌘ + ⌥ + ← / → |
| 音量增减 | Ctrl + ↑ / ↓ | ⌘ + ⌥ + ↑ / ↓ |
| 显示或隐藏桌面歌词 | Ctrl + L | ⌘ + ⌥ + L |
| 搜索 | Ctrl + F | ⌘ + F |
| 打开音乐文件 | Ctrl + O | ⌘ + O |
| 导入文件夹 | Ctrl + Shift + O | ⌘ + ⇧ + O |
| 返回或关闭当前面板 | Alt + ← / Esc | ⌥ + ← / Esc |
| 刷新当前页面 | F5 | F5 |
| 显示播放器 | Ctrl + Alt + M | ⌘ + ⌥ + M |

在「设置 → 快捷键」中可以重新绑定按键。全局快捷键默认关闭。启用后可使用含 Ctrl 或 Alt 的组合，macOS 也支持 Command（⌘）与 Option（⌥）。搜索快捷键只在应用内生效。遇到系统占用的组合键时可重新绑定。

## 数据位置

Windows 默认使用 `%LOCALAPPDATA%\AuralisMusic`。`settings.json` 存放偏好，`window.json` 存放窗口大小，`device.json` 存放本机生成的设备标识，`library.json` 记录本地路径、播放队列、历史和最近搜索。`covers` 保存封面。各音源的会话用 Windows DPAPI 加密后写入独立的 `.dpapi` 文件，退出登录会删除该音源的会话文件。请勿公开个人数据目录。

Linux 默认使用 `$XDG_DATA_HOME/AuralisMusic`，未指定时使用 `~/.local/share/AuralisMusic`。播放器创建的配置目录和文件仅授予当前用户读写权限。各音源按配置目录分开保存在系统钥匙环中，`.session` 只记录是否保存过会话。移动配置目录或跨系统迁移后请重新扫码。退出登录时请保持钥匙环可用。

macOS 默认使用 `~/Library/Application Support/AuralisMusic`。会话按音源及配置目录分开保存在登录钥匙串中，`.session` 文件只标记会话是否已保存。移动配置目录或换电脑后请重新登录。

旧版桌面用户如需迁移，请先关闭播放器。在同一 Windows 账户下，如果新目录尚未创建，可将 `%LOCALAPPDATA%\DangoMusicDesktop` 复制为 `%LOCALAPPDATA%\AuralisMusic`。已有新目录时请先备份，避免覆盖当前数据。使用 `--profile` 的用户可继续指定原路径。

可以从 PowerShell 指定另一份独立的数据目录，也可以把音乐文件或文件夹作为参数传入。

```powershell
.\dist\AuralisMusic.exe --profile "D:\AuralisMusicData" "E:\我的音乐"
```

## 移植范围和已知限制

- 保留原播放器的深色布局、粉色强调色、导航、封面墙和歌词页。窗口控件、字体渲染与浮窗适配了 Windows、Linux 和 macOS，细节会与原版有差异。3D 歌词入口仅保留注释，未引入游戏渲染、环境音效、人物跳舞或游戏联机代码。
- 原版的跨网络房间依赖外部服务。桌面版实现了独立的局域网协议，不能加入原版房间。自动化测试使用同机回环，尚未做跨实体设备的网络测试。
- 已验证三家平台的访客目录、专辑、歌手、封面和四个二维码入口。没有使用私人账号扫码，登录后的云端歌单操作、会员权限和在线播放仍需账号实测。QQ 音乐完整搜索有时不可用，此时会明确显示「搜索建议」，条目可能较少。QQ 音乐的红心歌曲请在官方客户端管理。
- 线上服务的接口、网络和账号策略可能变化。若二维码过期可重新打开登录窗口。无声时先检查播放栏的静音和输出设备，浮窗位置异常时在设置中重置。

## 从源码构建

### macOS 原生构建

在装有 Xcode Command Line Tools、Rust 稳定版和 Python 3 的 Mac 上，进入源码根目录。默认生成包含 Apple 芯片和 Intel 的通用应用。仅构建本机架构时可以省略添加另一个 Rust 目标，并在构建命令中加入 `--native`。

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash build-macos.sh --check --pack
```

`--check` 会运行本机常规测试。默认使用系统 `codesign` 临时签名，核对签名并运行程序的 `--version`。`--pack` 会额外调用 `hdiutil` 创建 DMG，并生成 ZIP、配套源码和校验文件。交付目录为 `dist/macos-1.8.8/`。源码快照还会保存在 `dist/archives/`，同版本的不同源码会保留独立文件。已缓存依赖时可加 `--offline` 限制 Cargo 下载。

```sh
# 在 Mac 上挂载并检查两个安装包，退出时卸载临时卷
bash scripts/macos/check-packages.sh dist/macos-1.8.8

# 按需选择真机测试项目
bash scripts/macos/check-runtime.sh --audio --keychain --ui
```

音频检查向当前输出设备发送静音，验证播放、暂停、跳转和结束。钥匙串检查写入再删除随机测试目录对应的模拟账号。界面检查会打开调试窗口，使用独立配置访问公开目录并保存 `qa/macos-ui-*/checks.txt` 与截图。外部播放器的逻辑可以用 `node scripts/macos/test-media.js` 离线检查，不会调用真实播放器。实际声音、蓝牙设备切换、扫码登录及外部控制授权需要另做交互测试。

### Linux

在 Linux 或 WSL 2 内使用 Linux 版 Rust 工具链。以下命令以 Ubuntu 22.04 x86_64 为例。本次使用 Rust 1.100.1、rustfmt 和 Clippy，依赖版本由 `Cargo.lock` 锁定。

```sh
sudo apt install build-essential pkg-config libasound2-dev libpulse-dev libdbus-1-dev \
  libxkbcommon-dev libxkbcommon-x11-0 libgl1-mesa-dev libegl1 libx11-dev \
  libxrandr-dev libxi-dev libxcursor-dev libwayland-dev fontconfig fonts-noto-cjk \
  ca-certificates curl python3 dpkg-dev desktop-file-utils squashfs-tools
bash build-linux.sh --check --pack
```

- 仅编译时使用 `bash build-linux.sh`，默认生成 `target/release/AuralisMusic`。可以设置 `CARGO_TARGET_DIR` 改变构建目录。
- `--check` 运行格式检查、Clippy 和常规测试。`--pack` 为 x86_64 生成 AppImage、Debian 包、源码包和 SHA-256 清单，输出到 `dist/linux/`。编译机的 glibc 版本可能影响成品所需的最低版本。
- 打包使用 [AppImage 官方 type2-runtime](https://github.com/AppImage/type2-runtime/tree/fedfad51acc2860b2916a1eef32ba4a500ff31ef)，下载后对照脚本中的 SHA-256 验证。也可用 `APPIMAGE_RUNTIME=/path/to/runtime-x86_64` 指定已下载的同版本文件。依赖和运行组件缓存齐全后使用 `--offline`。随附运行组件的许可见 [LICENSE-runtime.txt](packaging/linux/LICENSE-runtime.txt)。

Linux 运行测试使用独立的 Xvfb 显示、私有 D-Bus、临时钥匙环和两个虚拟声音输出端。运行下面的命令会测试默认设备切换、拔出重连、ALSA 回退、快捷键、MPRIS 和凭据读写。

```sh
sudo apt install dbus-x11 python3-dbus python3-gi python3-xlib gnome-keyring pulseaudio pulseaudio-utils \
  xvfb xauth xdotool openbox xcompmgr libgl1-mesa-dri ffmpeg
bash scripts/check-linux.sh --formats --ui
```

`--formats` 用 FFmpeg 生成九组本地静音样本，检查解码和定位。`--ui` 将左右声道不同频率的测试信号送入虚拟输出，回录检查静音缺口和波形突变。界面测试通过改变窗口背后的颜色实测透明度，检查缩放后模糊区域的边界、重启后的主题和经典黑的恢复。调试版使用临时配置，在 `qa/linux-*/` 保存截图和检查记录，并在 100%、125%、150% 缩放下拖动歌曲卡片并重启播放器，检查浮窗位置。界面测试会访问访客目录，`--offline` 仅限制 Cargo 下载。需要单独验证访客目录和扫码入口时可执行 `cargo test --locked provider::live -- --ignored --nocapture`，不会登录账号。

### Windows

使用 PowerShell 7 和 Windows x64 Rust 工具链。本次测试使用 Rust 1.100.1 的 `x86_64-pc-windows-gnu` 工具链及 MinGW-w64，需能从 PATH 找到 `gcc.exe` 和 `windres.exe`。执行检查还需 Rust 的 rustfmt 和 Clippy 组件。若安装了多个工具链，先给项目选择对应的 GNU 工具链。首次构建需要联网获取 `Cargo.lock` 锁定的依赖。

```powershell
.\build.ps1 -Check -Pack
```

可用 `-MingwBin 'D:\mingw64\bin'` 指定编译工具目录。原工作目录若已有 `.tools`，脚本会优先读取其中的本地工具及 `build.json` 配置。依赖已缓存时可执行 `.\build.ps1 -Offline -Check -Pack`。脚本只在构建进程中调整环境，退出后还原。只编译时也可直接运行 `cargo build --release --locked`，输出在 `target\release`。

每次成功运行 `build.ps1` 都会在 `dist\archives` 保存一份带版本号的源码压缩包，例如 `AuralisMusic-1.8.8-windows-source.zip`。同版本再次构建时，若压缩包内容不同，文件名会追加摘要以保留之前的备份。直接运行 Cargo 只会编译程序。

| 构建参数 | 行为 |
| --- | --- |
| `-TargetDir 'D:\AuralisMusicBuild'` | 指定编译缓存位置。某些 MinGW 版本无法链接中文路径，源码路径含非 ASCII 字符时脚本默认把中间文件放进临时目录。也可以主动指定纯英文目录，最终产物仍在项目的 `dist` 中 |
| `-Check` | 检查格式、运行 Clippy 和常规单元测试 |
| `-Pack` | 将 `AuralisMusic.exe`、`AuralisMusic-source.zip` 和 `SHA256SUMS.txt` 放进 `dist`，源码包排除用户数据、工具链、测试产物及构建缓存 |
| `-Smoke` | 用全零 PCM 测试 Windows 音频输出，把 EXE 单独复制到隔离目录，验证最小化、自动切歌、保存和退出 |
| `-Ffmpeg '路径\ffmpeg.exe'` | 另用本地 FFmpeg 把静音样本转为九组文件，验证时长、解码和双向跳转。仅用于测试 |
| `-ScreenTest` | 运行隔离的调试版，测试中英文界面、两种主题切换、无背景模糊时的显示、项目链接、复制按钮、四个浮窗的透明度，以及驾驶舱歌词的左右停靠、配色、玻璃字、译文、长句和最小化显示，截图和检查记录放到 `qa\run-*\ui`。需要桌面会话、可用音频设备和访客目录联网访问 |
| `-ProviderTest` | 联网测试公开目录、封面和登录二维码。二维码数据用后丢弃，不执行扫码登录 |
| `-Offline` | 只限制 Cargo 下载。显式启用联网检查时播放器仍会请求音乐平台 |

在有两个或更多可用输出设备的 Windows 电脑上，可单独运行 `cargo test --locked windows_output_routing -- --ignored --nocapture --test-threads=1`。该测试在进程内模拟默认输出变化，通过真实 WASAPI 音频会话核对设备切换、暂停、重连和固定设备行为，输出为静音，保留系统默认设置。

界面测试使用自己的无声样本和测试数据，不读取正常用户配置。`--smoke` 入口仅在调试版生效。编译资源脚本还提供 MSVC 路径，需要 Windows SDK 的 `rc.exe`，本次验证使用 GNU 构建。

## 源码与许可

`src/ui` 为原生界面、浮窗与快捷键，`src/client` 管理播放和音乐库，`src/audio` 负责解码与音频处理，`src/provider` 实现平台适配，`src/party` 包含局域网房间。`src/lyrics.rs`、`src/store.rs`、`src/system_media.rs` 分别处理歌词、本地数据与系统媒体会话。

AuralisMusic 采用 GPL-3.0，完整许可见 [LICENSE](LICENSE)。随附字体的许可见 [Inter](assets/fonts/Inter-LICENSE.txt) 和 [Auralis Han](assets/fonts/AuralisHan-LICENSE.txt)。Auralis Han 由 Noto Sans CJK SC 的 Regular 和 Bold 字重精简并改名。macOS 使用内置常规和粗体字形，Linux 在系统字体缺字时使用内置常规字形。如需重新生成，可参考 [字体脚本](scripts/linux/subset-font.py)。依赖清单及随附许可见 [THIRD-PARTY.txt](THIRD-PARTY.txt)。依赖变化时，在 PowerShell 7 中使用已缓存的 Windows GNU、Linux x86_64 和两个 macOS 目标的依赖运行 `scripts/notices.ps1` 更新清单。以上文本也可在「设置 → 通用 → 查看许可」中阅读。

## 项目来源与致谢

本项目由 sweetljk 基于原作者 [Sorihiko](https://github.com/Sorihiko) 的 [DangoMusic](https://github.com/Sorihiko/DangoMusic) 1.8.0 改写，原项目采用 GPL-3.0。参考提交为 [`c3999de4c01fb627f91a1d5a9a23fdd5b17b661a`](https://github.com/Sorihiko/DangoMusic/commit/c3999de4c01fb627f91a1d5a9a23fdd5b17b661a)。

Adapted from Sorihiko/DangoMusic under GPL-3.0.

桌面版使用 AuralisMusic 名称和渐变紫蓝音波图标，独立实现 Windows、Linux 和 macOS 播放器、界面、音源客户端和浮窗。桌面版由 [sweetljk](https://github.com/sweetljk) 维护，与原项目独立发布。
