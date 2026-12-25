<div align="center">

<img src="assets/logo.svg" alt="Ramen Logo" width="104" />

# Ramen

**专为 Windows 打造的毫秒级原生全盘文件极速搜索工具**

基于 **Rust + [NSH](https://github.com/longbridge/nsh) `0.11.0` + [Bento](https://github.com/Summe-rsnow/Bento) `v2.2.2`** 构建，集成 **[goz](https://github.com/mustafaahci/goz)** NTFS 索引服务，纯原生渲染。

<p>
  <a href="https://github.com/Summe-rsnow/Ramen/releases"><img src="https://img.shields.io/github/v/release/Summe-rsnow/Ramen?style=flat-square&label=Release&color=f97316" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/Rust-2024-orange?style=flat-square&logo=rust" alt="Rust 2024" />
  <img src="https://img.shields.io/badge/NSH-0.11.0-6366f1?style=flat-square" alt="NSH 0.11.0" />
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2B-0ea5e9?style=flat-square" alt="Platform Windows 10+" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-146c2e?style=flat-square" alt="License Apache-2.0" /></a>
</p>

<p>
  <a href="https://github.com/Summe-rsnow/Ramen/releases">下载 Release</a> ·
  <a href="#-搜索语法与快捷键">语法与快捷键</a> ·
  <a href="https://github.com/Summe-rsnow/Bento#-家族工具集">Bento 家族工具集</a>
</p>

</div>

---

## ✨ 核心特性

- **毫秒级全盘检索**：后台由 `gozd` Windows 服务直接读取 NTFS `$MFT` 与 USN 日志维护实时增量索引；前端以普通用户权限运行，避免每次启动 UAC 弹窗。
- **开箱即用的服务管理与实时进度**：安装包已内置 `gozd.exe` 并自动注册启动服务；便携版内置一键安装 / 启动 / 升级 / 卸载引导与分卷索引构建实时进度展示（顶栏与底栏同步提示盘符与完成卷数）。
- **高效检索体验**：支持区分大小写、目录作用域限定、8 类文件筛选芯片（边缘渐隐横向滚动）、多列排序、贴边虚拟化结果列表、鼠标中键定位 / 侧键返回、悬停快捷操作及右键「移至回收站」（原生 `move_to_trash`）。
- **全局唤起与桌面集成**：内置可视化快捷键录制/解绑（默认全局 `Alt+Space`）、浅/深/跟随系统主题、静默开机自启、系统托盘常驻、窗口记忆与自动更新检测。

---

## ⌨️ 搜索语法与快捷键

| 语法示例 | 说明 | 快捷键 | 功能 |
|---|---|---|---|
| `*.rs` / `ext:pdf;docx` | 扩展名匹配 | `Alt+Space` | 全局显隐窗口并聚焦搜索框 |
| `folder:` | 仅匹配文件夹 | `Ctrl+F` / `Ctrl+L` | 聚焦并全选搜索框 |
| `size:>10mb` | 按文件体积筛选 | `Enter` / `Ctrl+Enter` | 打开选中项 / 资源管理器定位 |
| `dm:today` | 按修改日期筛选 | `Ctrl+C` | 复制选中项完整路径 |
| `regex:` / `!exclude` | 正则匹配 / 排除关键词 | `Ctrl+,` | 打开设置与服务管理 |
| `C:\path\` | 限定路径范围 | `Esc` | 逐级关闭弹窗 / 清空 / 隐藏至托盘 |

---

## 🚀 快速开始

### 下载安装

前往 [GitHub Releases](https://github.com/Summe-rsnow/Ramen/releases) 下载 Windows 安装包（`.exe`，自动配置索引服务）或便携包（`.zip`）。

### 从源码运行

需要 [Rust](https://www.rust-lang.org/tools/install)（Edition 2024）与 [NSH CLI](https://nsh.dev/docs/installation)：

```bash
.\scripts\fetch-gozd.ps1 -OutDir target\debug   # 可选：拉取随包 gozd.exe
nsh run                                          # 运行开发版
nsh check && nsh test                            # 检查与测试
nsh package --target windows                     # 打包 Windows 发行版
```

---

## ⚠️ 说明

全盘 NTFS 索引能力仅适用于 Windows 环境；`gozd` 服务首次安装或启停时需要一次 UAC 提权，通信管道强制校验 `SYSTEM` / `Administrators` 所有者。

## 📄 开源协议

[Apache License 2.0](LICENSE) · 索引引擎组件来自 [mustafaahci/goz](https://github.com/mustafaahci/goz)（MIT） · 属于 [Bento 家族工具集](https://github.com/Summe-rsnow/Bento#-家族工具集)
