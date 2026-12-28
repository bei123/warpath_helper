# 战火勋章助手

Windows 桌面助手，用来操作《战火勋章》的海军训练与进攻、联盟竞答、蛋糕冲分，并导出公会 / 赛季战场数据。

界面是 Flutter，后端是 Rust。发行包里对应两个程序：

- `warpath_helper_ui.exe`：控制台
- `warpath_helper.exe`：识别、点击、数据分析

## 使用前

- 仅支持 Windows 10 / 11 x64。
- 界面和后端都会以管理员身份启动。双击后请在 UAC 提示里选允许。
- 同时只能开一个界面实例、一个数据分析任务。海军、竞答、蛋糕会操作游戏窗口，同一时间只能运行其中一个。
- 请保持 `warpath_helper.exe`、`samples`、`models`、`cake_templates` 和界面在同一目录。

## 安装

从 [GitHub Releases](https://github.com/bei123/warpath_helper/releases) 下载安装包或便携 zip。本地打包后也可以直接用：

```text
dist\warpath_helper-Setup-1.3.6.exe
dist\warpath_helper\warpath_helper_ui.exe
```

安装包默认装到当前用户目录。装好后启动 `warpath_helper_ui.exe`。

旧版如果更新后退出却未完成安装，请在新版发布后手动覆盖安装到原目录一次。新版会等待更新程序确认启动，安装后核对原目录的 version.txt；诊断文件位于 %TEMP%\warpath_helper_update 下各次更新的独立目录。

## 功能

### 海军训练与进攻

自动查找游戏窗口，识别海军界面后循环训练和进攻。

- 只识别、指定轮数、持续循环
- 可指定指挥官昵称（不含联盟前缀）
- 可设置保留预备役人数
- 可等两队清零后再补兵
- 可手动点选目标
- 实验性后台模式：窗口可被遮挡，但不能最小化

前台模式如果没能自动切到游戏，请在 5 秒内点一下游戏窗口。运行中按住 `F10` 或点停止都会结束。

### 数据分析

从公开接口拉取数据并生成 Excel / JSON，默认写到程序目录下的 `warpath_reports`。

- 单个公会、多个公会
- 全服联盟排行
- 赛季战场：单场次或该结束日下全部场次
- 成员名单日期和战绩起止日期可以分开选

当天数据可能尚未更新，这时把名单日期改成前一天。日期格式是 `YYYYMMDD`。不传日期时，默认用昨天。

### 联盟竞答

按公开题库匹配联盟竞答。可以搜题目或答案，也可以让助手看游戏画面，标出对应的 A/B/C/D。打开「自动点击答案」后，匹配成功会点击游戏里的对应选项。

答题只有 20 秒，先点「开始抢答」让识别保持运行。题目一出现就会匹配并点击。识别时请让竞答界面留在游戏窗口里。点击时助手会切到游戏窗口。

如果识别到题目但题库里搜不到，会立刻把当前画面存到 `quiz_misses\`，并附上识别出的题目和选项。题目还在淡入、休息提示或报名页时不会记未命中。倒计时结束后正确答案只会闪一下，助手会立刻抓住绿色「正确」选项，用揭晓前缓存的选项文字写入本地题库；只有题目足够接近时才会更新已有条目，下次就能直接匹配。

题库来自 `https://i.dmzgame.com/warpath/wiki/json/db-dati.json`，下载一次后在本地搜索。揭晓后记下的新题会立刻写进本地题库，并提交到 `https://relay.2000gallery.art/warpath/learned` 等待管理后台复核。复核通过后，其他设备打开助手或开始抢答时会合并这些新题。本机刚揭晓的答案不会被尚未更新的共享题库覆盖。点「更新题库」会重新下载官方题库，同时保留已经学会的题目。

### 蛋糕冲分

识别蛋糕小游戏里下落的三种蛋糕，并优先点击高价值目标。

| 档位 | 分值 |
| --- | --- |
| 高价值 | 6 |
| 中价值 | 3 |
| 低价值 | 1 |

先框选蛋糕出现的区域，再分别截取三种蛋糕模板。模板请只框一整颗蛋糕，尽量贴边，不要带太多背景，也不要超过 `280x280`。

开始检测后可以先看识别数量和耗时；确认稳定后再点「开始点击」。检测时游戏区域上会画出识别方框，并跟着蛋糕下落移动。点击时仍显示全部蛋糕框。高价值金色、中价值紫色、低价值橙色。点击中可按 `F8` 暂停，`F9` 或界面停止结束。把鼠标移到左上角也会紧急停止。

截屏优先走 DXGI，失败时回退到 GDI。默认识别阈值 `0.62`，点击间隔 `8ms`，按住 `4ms`。点击时会按下落速度提前瞄准，同一档蛋糕会连续点击，两颗之间会留出间隔。测试视频请重新框选播放窗口。

区域保存在 `cake_config.json`，模板保存在 `cake_templates\1.png`、`2.png`、`3.png`。

## 更新

启动时会静默检查更新。发现新版本会弹出安装提示；当前已是最新版本时不打扰。也可以随时点「检查更新」。

助手会同时查看这些来源，并安装较新的版本。同一版本时使用先找到的来源，因此 relay 优先：

1. `https://relay.2000gallery.art/warpath`
2. 环境变量 `WARPATH_UPDATE_URL`
3. 程序目录里的 `update_source.txt`，一行一个额外地址
4. 公开仓库的 GitHub Release
5. Cloudflare 备用包

下载后会校验 SHA256。GitHub 访问失败时改用 Cloudflare。

1.2.5 起，客户端会向更新源上报设备硬件信息、运行日志和 `quiz_misses` 截图。上报地址与更新源相同，优先走 relay。

## 自建更新服务

自建更新源是 Node 服务，可部署到 Windows 或 Linux。需要 Node.js 18 或更高版本，没有额外 npm 依赖。启动后会自动从公开仓库的 GitHub Release 拉取安装包，默认每 5 分钟检查一次。GitHub 版本不高于本地时，会继续使用当前包。服务同时提供共享题库 `GET/POST /learned`。客户端提交的新答案会进入待审核队列，管理页「题库管理」通过后才会发布。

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

默认监听 `8787`。用户电脑要能访问这个地址，例如同一局域网的 `http://192.168.1.10:8787`，或自己的域名。如果把服务挂到已有站点的子路径，反向代理需要把该路径转到本服务，例如 `https://example.com/warpath` 转到 `http://127.0.0.1:8787/`。

如果这台机器暂时访问不了 GitHub 或 Cloudflare，可以设置出站代理：

```bash
HTTPS_PROXY=http://127.0.0.1:7890 HTTP_PROXY=http://127.0.0.1:7890 PORT=8787 ./start.sh
```

也可以先手动把本地安装包放进更新目录：

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\publish-local-update.ps1
```

Cloudflare 备用包可用下面的脚本发布：

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\publish-update.ps1
```

管理页在 `http://服务器:8787/admin`。通过反代时打开对应前缀下的 `/admin`。页面是 Vue 静态文件，放在 `server/admin/`。首次启动会在 `server/data/admin_token.txt` 生成管理口令，也可用环境变量 `ADMIN_TOKEN` 指定。

| 环境变量 | 默认值 | 说明 |
| --- | --- | --- |
| `PORT` | `8787` | 监听端口 |
| `DATA_DIR` | `server/data` | 设备、日志、截图、共享题库 |
| `UPDATE_DIR` | `DATA_DIR/updates` | 安装包和 `latest.json` |
| `GITHUB_REPO` | `bei123/warpath_helper` | 自动同步的仓库 |
| `SYNC_SECONDS` | `300` | GitHub 检查间隔 |
| `ADMIN_TOKEN` | 首次启动生成 | 管理页口令 |
| `HTTPS_PROXY` / `HTTP_PROXY` | 空 | 访问 GitHub 和 Cloudflare 的出站代理 |

设备信息保存在 `data/devices\`，运行日志保存在 `data/logs\`，未命中截图保存在 `data/misses\`，共享题库保存在 `data/learned.json`。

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
- `dist\warpath_helper-Setup-1.3.6.exe`
- `dist\warpath_helper-1.3.6-windows-x64.zip`

没有安装 Inno Setup 6 时仍会生成发行目录和 zip。发行版本以 `Cargo.toml` 为准；同步更新 `Cargo.lock` 和 `ui/pubspec.yaml` 的版本，Flutter 的 `+数字` 为构建号。打包、CI、发布前执行 `./scripts/release-version.ps1` 校验，传入版本或标签去掉 v 后必须一致。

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

完整参数见：

```powershell
.\target\release\warpath_helper.exe --help
```

## 故障恢复

- 海军截图失败后在原窗口重试；竞答循环会重新连接唯一游戏窗口，丢弃旧题缓存。非答题画面属于正常等待，不计入 OCR 故障。
- 蛋糕点击时游戏离开前台会暂停点击。蛋糕循环截图失败或连续 3 秒无新帧时重建截图器并暂停点击，确认窗口和框选位置后按 F8 恢复。
- 连续故障按 100、200、400、800 毫秒退避，最多重试 12 次或在 10 秒后停止重试；不打断已经进入的系统调用。恢复不会重放整轮操作。海军和竞答可按 F10，蛋糕可按 F9 停止。

## 测试

`cargo test --test regression` 对同一张竞答图按宽度 1280、1600、1920 等比缩放，检查答案、选项坐标和选中状态。另以海军样例和本地 `failures/` 中以 `attack_`、`base_`、`probe_` 开头的 PNG 检查竞答误识别。失败截图不提交到仓库。


```powershell
cargo test
cd ui
flutter test
flutter analyze
```

`cargo test` 会用 `samples\image(1).webp` 到 `image(5).webp` 核对识别坐标。

## GitHub Actions

CI 和 Release 复用 .github/workflows/build.yml（Windows 2022、Rust 1.100.0、Flutter 3.24.5）。

- PR 并行执行 Rust 测试和 Flutter 测试、静态分析；只改 docs/ 或根目录 Markdown 时保留检查但跳过构建。
- 推送 main 或手动运行 CI 时额外生成安装包、便携 ZIP 和 SHA256SUMS.txt。构建产物和失败日志保留 7 天。
- 本地用 ./scripts/ci-build.ps1 -TestOnly 运行检查，去掉 -TestOnly 执行完整打包。Flutter 需在 PATH 中。
- 发布前同步 Cargo.toml、Cargo.lock 和 ui/pubspec.yaml。推送新标签 vX.Y.Z 或手动运行 Release 并填写已存在的同名标签。必须包含 v，且标签所指提交需包含新版构建脚本。
- 发布任务核对标签提交和 SHA256，上传草稿并下载比对后才公开。已有同名发布或草稿时不会覆盖；若中途失败，先检查草稿和日志，再决定是否移除未发布的草稿并重试。

## 目录

```text
src\                 Rust 后端
ui\                  Flutter 界面
server\              自建更新、共享题库和上报服务
server\admin\        Vue 管理页
workers\quiz-bank\   Cloudflare 共享题库和备用更新包
samples\             识别样例图
assets\              OCR 字符表
installer\           Inno Setup 脚本
scripts\             OCR 模型下载、CI 打包和更新发布
package.ps1          编译并打包
update_source.txt    额外更新地址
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

- 后台模式依赖 Windows Graphics Capture；失败时会回退到 PrintWindow。
- 数据分析接口默认校验证书。只有排查证书问题时才设置 `WARPATH_SSL_VERIFY=0`。
- 游戏如果以管理员权限运行，助手也需要同样权限才能点击。
