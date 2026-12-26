# 战火勋章助手

Windows 桌面助手，用来操作《战火勋章》的海军训练与进攻、联盟竞答、蛋糕冲分，并导出公会 / 赛季战场数据。

界面是 Flutter，后端是 Rust。发行包里对应两个程序：

- `warpath_helper_ui.exe`：控制台
- `warpath_helper.exe`：识别、点击、数据分析

## 功能

### 往死里刷！！

自动查找游戏窗口，识别海军界面后循环训练和进攻。

- 只识别、指定轮数、持续循环
- 可指定指挥官昵称（不含联盟前缀）
- 可设置保留预备役人数
- 可等两队清零后再补兵
- 可手动点选目标
- 实验性后台模式：窗口可被遮挡，但不能最小化
- 运行中按住 `F10` 或点停止都会结束

前台模式如果没能自动切到游戏，请在 5 秒内点一下游戏窗口。助手双击后会请求管理员权限，启动时请在 UAC 提示里选允许。

### 数据分析

从公开接口拉取数据并生成 Excel / JSON，默认写到程序目录下的 `warpath_reports`。

- 单个公会、多个公会
- 全服联盟排行
- 赛季战场：单场次或该结束日下全部场次
- 成员名单日期和战绩起止日期可以分开选

当天数据可能尚未更新，这时把名单日期改成前一天。

### 联盟竞答

按公开题库匹配联盟竞答。可以搜题目或答案，也可以让助手看游戏画面，标出对应的 A/B/C/D。打开「自动点击答案」后，匹配成功会点击游戏里的对应选项。

答题只有 20 秒，先点「开始抢答」让识别保持运行。题目一出现就会匹配并点击。

如果识别到题目但题库里搜不到，会立刻把当前画面存到 `quiz_misses\`，并附上识别出的题目和选项。题目还在淡入、休息提示或报名页时不会记未命中。倒计时结束后正确答案只会闪一下，助手会立刻抓住绿色「正确」选项，用揭晓前缓存的选项文字写入本地题库；只有题目足够接近时才会更新已有条目，下次就能直接匹配。

题库来自 `https://i.dmzgame.com/warpath/wiki/json/db-dati.json`，下载一次后在本地搜索。揭晓后记下的新题会写进本地题库，并自动上传到共享题库。共享题库优先使用 `https://relay.2000gallery.art/warpath/learned`，连不上时再改用 Cloudflare。其他设备打开助手或开始抢答时会自动合并这些新题。点「更新题库」会重新下载官方题库，同时保留已经学会的题目。识别时请让竞答界面留在游戏窗口里。点击时助手会切到游戏窗口。

### 蛋糕冲分

识别蛋糕小游戏里下落的三种蛋糕，并优先点击高价值目标。

- 高价值：`6` 分
- 中价值：`3` 分
- 低价值：`1` 分

先框选蛋糕出现的区域，再分别截取三种蛋糕模板。模板请只框一整颗蛋糕，尽量贴边，不要带太多背景，也不要超过 `280x280`。

开始检测后可以先看识别数量和耗时；确认稳定后再点「开始点击」。检测时游戏区域上会画出识别方框，并跟着蛋糕下落移动。点击时仍显示全部蛋糕框。高价值金色、中价值紫色、低价值橙色。点击中可按 `F8` 暂停，`F9` 或界面停止结束。把鼠标移到左上角也会紧急停止。

截屏优先走 DXGI，失败时回退到 GDI。默认识别阈值 `0.62`，点击间隔 `8ms`，按住 `4ms`。点击时会按下落速度提前瞄准，同一档蛋糕会连续点击，两颗之间会留出间隔。测试视频请重新框选播放窗口。海军、竞答和蛋糕不能同时运行。

区域保存在 `cake_config.json`，模板保存在 `cake_templates\1.png`、`2.png`、`3.png`。

## 直接使用

安装包：

```text
dist\warpath_helper-Setup-1.2.6.exe
```

或直接运行发行目录：

```text
dist\warpath_helper\warpath_helper_ui.exe
```

请保持 `warpath_helper.exe`、`samples`、`models`、`cake_templates` 和界面在同一目录。

## 开发环境

- Windows 10 / 11 x64
- Rust（edition 2024）
- Flutter Windows
- Visual Studio，带 Windows 桌面 C++ 工具链
- 打包安装包时还需要 Inno Setup 6

OCR 模型开发时放在：

```text
models\PP-OCRv6_rec_small.onnx
```

发行包会把它复制到发行目录的 `models\`。模型不进仓库，可用下面的脚本下载并校验：

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\fetch-ocr-model.ps1
```

## 本地运行

先编译后端：

```powershell
cargo build --release
```

再启动界面：

```powershell
cd ui
flutter pub get
flutter run -d windows
```

界面会向上查找带 `samples` 的目录，并优先使用同目录的 `warpath_helper.exe`，否则使用 `target\release\warpath_helper.exe`。

## 打包

```powershell
powershell -ExecutionPolicy Bypass -File .\package.ps1
```

脚本会编译后端和界面，生成：

- `dist\warpath_helper\`
- `dist\warpath_helper-Setup-1.2.6.exe`
- `dist\warpath_helper-1.2.6-windows-x64.zip`

没有安装 Inno Setup 6 时仍会生成发行目录和 zip。

可用环境变量覆盖安装包版本，例如 `$env:APP_VERSION = "1.2.6"`。

应用内可点「检查更新」。助手会优先查看 `https://relay.2000gallery.art/warpath`，再查看 `update_source.txt` 里的额外地址、公开仓库的 GitHub Release 和 Cloudflare 备用包，并安装较新的版本。同一版本时使用 relay 上的安装包。`update_source.txt` 一行一个额外地址。GitHub 可直接下载安装包；GitHub 访问失败时改用 Cloudflare。Cloudflare 备用包可用下面的脚本发布：

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\publish-update.ps1
```

自建更新源改成 Node 服务，可直接部署到 Linux。启动后会自动从公开仓库的 GitHub Release 拉取安装包，默认每 5 分钟检查一次。GitHub 版本不高于本地时，会继续使用当前包。1.2.5 起客户端默认向 `https://relay.2000gallery.art/warpath` 上报设备硬件信息、运行日志和 `quiz_misses` 截图。

Windows 本机：

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\serve-update.ps1
```

Linux 服务器：

```bash
cd server
chmod +x start.sh
PORT=8787 ./start.sh
```

如果这台机器暂时访问不了 GitHub，仍可手动把本地安装包放进更新目录：

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\publish-local-update.ps1
```

默认监听 `8787` 端口。用户电脑要能访问这个地址，例如同一局域网的 `http://192.168.1.10:8787`，或你自己的国内服务器域名。已经装好的旧版本不会读取新的更新逻辑，需要先手动安装一次 1.2.6。

当前这台服务器上的更新服务监听 `8788`。局域网可写 `http://192.168.0.74:8788`。公网默认使用 `https://relay.2000gallery.art/warpath`。站点根路径仍由原来的 relay 服务使用。服务器访问 GitHub 和 Cloudflare 时走代理 `http://192.168.0.51:7897`。

管理页在 `http://服务器:8787/admin`。通过反代时打开 `https://relay.2000gallery.art/warpath/admin`。首次启动会在 `server/data/admin_token.txt` 生成管理口令，也可用环境变量 `ADMIN_TOKEN` 指定。设备信息保存在 `server/data/devices\`，运行日志保存在 `server/data/logs\`，未命中截图保存在 `server/data/misses\`。

## GitHub Actions

推送到 `main` 或打开 Pull Request 时，`.github/workflows/ci.yml` 会在 `windows-2022` 上跑测试并打包，产物可在对应 Actions 运行页下载。当前固定 Flutter 3.24.5，需要 Visual Studio 2022。

打 `v*` 标签并推送后，`.github/workflows/release.yml` 会发布 GitHub Release，附带安装包和便携 zip：

```powershell
git tag v1.0.0
git push origin v1.0.0
```

也可以在 Actions 页面手动运行 Release，并填写标签名。

## 命令行

后端也可以单独运行。常用例子：

```powershell
# 用样例图做识别自检
.\target\release\warpath_helper.exe --test

# 只探测编制位置，不点击
.\target\release\warpath_helper.exe --probe

# 训练并进攻 3 轮
.\target\release\warpath_helper.exe --rounds 3

# 持续循环，并保留 500 预备役
.\target\release\warpath_helper.exe --loop --keep 500

# 单个公会分析
.\target\release\warpath_helper.exe --data --data-mode single --gid 58008 --current-date 20261223 --start-date 20261201 --end-date 20261223

# 赛季列表
.\target\release\warpath_helper.exe --data --data-mode seasons

# 搜索竞答题库
.\target\release\warpath_helper.exe --quiz-search 卢沟桥

# 同步共享竞答题库
.\target\release\warpath_helper.exe --quiz-sync

# 重新下载联盟竞答题库
.\target\release\warpath_helper.exe --quiz-update

# 识别当前游戏画面里的竞答
.\target\release\warpath_helper.exe --quiz

# 识别后点击对应选项
.\target\release\warpath_helper.exe --quiz --quiz-click
.\target\release\warpath_helper.exe --quiz-loop --quiz-click

# 用截图识别竞答
.\target\release\warpath_helper.exe --quiz-image .\samples\quiz.png

# 框选蛋糕区域
.\target\release\warpath_helper.exe --cake-select

# 截取高价值蛋糕模板
.\target\release\warpath_helper.exe --cake-template 1

# 识别蛋糕区域
.\target\release\warpath_helper.exe --cake

# 持续识别并点击蛋糕
.\target\release\warpath_helper.exe --cake-loop --cake-click

# 用截图识别蛋糕
.\target\release\warpath_helper.exe --cake-image .\samples\cake.png
```

日期格式是 `YYYYMMDD`。不传日期时，默认用昨天。

完整参数见：

```powershell
.\target\release\warpath_helper.exe --help
```

## 测试

```powershell
cargo test
cd ui
flutter test
flutter analyze
```

`cargo test` 会用 `samples\image(1).webp` 到 `image(5).webp` 核对识别坐标。

## 目录

```text
src\                 Rust 后端
ui\                  Flutter 界面
samples\             识别样例图
assets\              OCR 字符表
installer\           Inno Setup 脚本
scripts\             OCR 模型下载和 CI 打包
package.ps1          编译并打包
.github\workflows\   自动构建和发行
models\              OCR 模型（本地生成，不进仓库）
learned\             运行中学习到的目标名称
failures\            失败截图
quiz_misses\         题库未命中的竞答截图
cake_templates\      三种蛋糕模板
cake_config.json     蛋糕区域和点击参数
warpath_reports\     数据分析输出
```

## 说明

- 同时只能开一个界面实例、一个数据分析任务。海军、竞答、蛋糕会操作游戏窗口，同一时间只能运行其中一个。
- 界面和后端都会以管理员身份启动，双击后需要通过 UAC 确认。
- 后台模式依赖 Windows Graphics Capture；失败时会回退到 PrintWindow。
- 数据分析接口默认校验证书。只有排查证书问题时才设置 `WARPATH_SSL_VERIFY=0`。
