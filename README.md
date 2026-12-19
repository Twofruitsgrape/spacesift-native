# SpaceSift (Tauri 2 · v3.0.0)

> Windows 磁盘空间分析 + 本地多格式**文件内容全文检索** + 绿色便携版（Tauri 2 + Rust + React + Fluent 2）

![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4)
![Stack](https://img.shields.io/badge/Stack-Tauri%202%20%7C%20Rust%20%7C%20React%20%7C%20SQLite%20FTS5-2563EB)
![License](https://img.shields.io/badge/License-MIT-06B6D4)

## 核心特性

- **仿 SpaceSniffer 实时动态扫描与多层嵌套树图**
  - Rust 流式扫描（每 150 ms 推送快照），边扫边长出方块并高亮正在扫描的目录（支持随时停止）
  - **Squarified** 平衡矩形算法，最多 4 层嵌套分布视图，悬停跟随鼠标的悬浮预览卡（再小方框也能看清完整名称、占比、大小和路径）
  - 右键自定义 Fluent 2 菜单：打开文件/文件夹、**打开文件所在文件夹（资源管理器定位）**、预览正文、复制完整路径、移至回收站
- **动态后缀名筛选（双向联动）**
  - 自动按扫描目录（或下钻子目录 / 全部已索引库）中实际存在的后缀名生成筛选胶囊，按占用空间降序全量平铺换行
  - 点击任意后缀同时筛选**左侧树图**与**右侧检索结果列表**
- **本地多格式文件内容全文检索（SQLite FTS5 + 中文 CJK Bigram）**
  - **建一次索引，重启秒搜**（按 `(size, mtime)` 增量更新，自动清理已删文件）
  - 支持 `当前目录`（自动继承父级索引，严格隔离不串目录）与 `所有已索引` 跨库合并去重检索
  - 支持 `ext:pdf` 后缀过滤、中文单字/双字/多词检索、BM25 相关性排序与滑出式正文预览高亮抽屉
  - **流式有界多线程工作池 + 真正可秒停取消 + 性能模式（省资源 / 均衡 / 高速）**，低配 Windows 电脑同样顺畅
- **真正绿色便携模式**
  - 全文索引库、配置文件 `settings.json` 与 WebView2 缓存全部统一存放在软件同目录的 `data\` 文件夹中，删除或迁移整个目录即可，C 盘零残留（仅当安装于只读目录时自动回退至 `%LOCALAPPDATA%`）
- **Windows 11 Fluent 2 浅色通透 / 深色一键切换 + 中英双语切换**

## 支持的文件格式（150+ 后缀）

| 类别 | 格式 | 解析方式 |
|---|---|---|
| Office / WPS / 开放文档 / OFD | `.docx` `.docm` `.dotx` `.xlsx` `.xlsm` `.xlsb` `.xls` `.pptx` `.pptm` `.doc` `.ppt` `.odt` `.ods` `.odp` `.wps` `.et` `.dps` `.ofd` `.rtf` | `zip+xml` / `calamine` / `cfb` (OLE2) |
| PDF 文档 | `.pdf` | `pdfium.dll`（可选运行库，随 Release 便携包附带） |
| CAD 图纸 | `.dxf` `.dwg` `.ctb` `.stb` `.lsp` `.scr` | 自研 DXF / LibreDWG `dwg2dxf.exe` 或 ODA（可选） |
| 三维模型 / SolidWorks | `.step` `.stp`（含 `\X2\` 解码）`.iges` `.igs` `.obj` `.stl` `.ply` `.3mf` `.sldprt` `.sldasm` `.slddrw` | 纯 Rust 解析 + OLE2 流读取 |
| 工程仿真 | COMSOL `.mph`、MATLAB `.mat` `.mlx` `.mdl` `.slx` `.slxc` `.mldatx`、CAE `.inp` `.cdb` `.anf` `.wbpj` `.dat` `.sta` `.jnl` `.rpy` `.nb` | 流式 ZIP / JSON / XML / 文本 |
| 脑图 / 流程图 / 电子书 / 邮件 | `.epub` `.fb2` `.opml` `.xmind` `.mm` `.vsdx` `.drawio` `.mmd` `.mermaid` `.puml` `.eml` `.msg` | `mailparse` / `cfb` / `zip+xml` |
| 压缩包 | `.zip`（条目名 + 内层文本）`.tar` `.tgz` `.gz` `.rar` `.7z` | Rust `zip`/`tar`/`flate2` + 自动探测 `7z.exe`/`UnRAR.exe` |
| 文本 / 代码 / 配置 | 70+ 常见后缀 | 自动编码探测（UTF-8 / UTF-16 LE/BE / GB18030 / Big5 / Shift-JIS） |
| 图片 OCR（可选） | `.png` `.jpg` `.jpeg` `.bmp` `.tif` `.tiff` `.webp` | Tesseract OCR（默认关闭，可在设置页开启） |

## 下载与使用

直接前往 [Releases](../../releases) 下载 `SpaceSift-3.0.0-windows-x64-portable.zip`，解压后双击 `SpaceSift.exe` 即可运行（依赖系统自带 Microsoft Edge WebView2 Runtime，Windows 11 默认已安装）。

## 从源码构建

环境要求：
- Node.js 20+
- Rust (stable, `x86_64-pc-windows-msvc`) + Visual Studio Build Tools (C++ 桌面开发)

```powershell
npm install
npx tauri build --no-bundle
# 产物位置: src-tauri/target/release/spacesift.exe
# 运行时回归测试:
cd src-tauri
cargo test --lib
```

## 第三方组件说明

便携发行包中附带以下可选组件（删掉对应文件不影响其余格式）：
- **PDFium**（`pdfium.dll`）：BSD-3-Clause
- **LibreDWG**（`dwg2dxf.exe` / `libredwg-0.dll` / `libiconv-2.dll`）：GPL-3.0-or-later，仅通过独立子进程调用，主程序未链接任何 GPL 代码
- **Tesseract 语言包**（`tessdata/*.traineddata`）：Apache-2.0

## 相关仓库与历史版本

- 旧 C++ 原生版（Dear ImGui + DX11 · v2.3.6）已完整保留在本仓库的备份标签：[`v2.3.6-cpp-archive`](../../tree/v2.3.6-cpp-archive)（可随时回滚）
- 独立 Tauri 2 镜像仓库：[spacesift-tauri](https://github.com/Twofruitsgrape/spacesift-tauri)
- 早期版本：[spacesift](https://github.com/Twofruitsgrape/spacesift)

## License

MIT
