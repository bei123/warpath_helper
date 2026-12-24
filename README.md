# 战火勋章助手

Windows 桌面助手，用来操作《战火勋章》的海军训练与进攻，并导出公会 / 赛季战场数据。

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

前台模式如果没能自动切到游戏，请在 5 秒内点一下游戏窗口。游戏若以管理员权限运行，助手也需要同样权限。

### 数据分析

从公开接口拉取数据并生成 Excel / JSON，默认写到程序目录下的 `warpath_reports`。

- 单个公会、多个公会
- 全服联盟排行
- 赛季战场：单场次或该结束日下全部场次
- 成员名单日期和战绩起止日期可以分开选

当天数据可能尚未更新，这时把名单日期改成前一天。

## 直接使用

安装包：

```text
dist\战火勋章助手-Setup-1.0.0.exe
```

或直接运行发行目录：

```text
dist\warpath_helper\warpath_helper_ui.exe
```

请保持 `warpath_helper.exe`、`samples`、`models` 和界面在同一目录。

## 开发环境

- Windows 10 / 11 x64
- Rust（edition 2024）
- Flutter Windows
- Visual Studio，带 Windows 桌面 C++ 工具链
- 打包安装包时还需要 Inno Setup 6

OCR 模型开发时放在：

```text
.deps\rapidocr_onnxruntime\models\ch_PP-OCRv3_rec_infer.onnx
```

发行包会把它复制到 `models\`。模型不进仓库，可用下面的脚本下载并校验：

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
- `dist\战火勋章助手-Setup-1.0.0.exe`

可用环境变量覆盖安装包版本，例如 `$env:APP_VERSION = "1.0.1"`。

## GitHub Actions

推送到 `main` 或打开 Pull Request 时，`.github/workflows/ci.yml` 会在 Windows 上跑测试并打包，产物可在对应 Actions 运行页下载。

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
learned\             运行中学习到的目标名称
failures\            失败截图
warpath_reports\     数据分析输出
```

仓库里还留有早期 Python 脚本（`shua.py`、`auto.py` 等），当前发行流程以 Rust 后端和 Flutter 界面为准。

## 说明

- 同时只能开一个界面实例、一个海军后端、一个数据分析任务。
- 后台模式依赖 Windows Graphics Capture；失败时会回退到 PrintWindow。
- 数据分析接口默认校验证书。只有排查证书问题时才设置 `WARPATH_SSL_VERIFY=0`。
