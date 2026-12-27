# Ramen Design Document

## 1. Product Purpose & Targets

**Ramen** is an ultra-fast native desktop file search utility (an Everything replacement powered by the [`goz`](https://github.com/mustafaahci/goz) NTFS MFT + USN journal daemon `v0.7.2`), built on **Native Shell (NSH 0.11.1)** and the shared **`Bento`** UI/desktop toolkit (`bento` `v2.2.3`).

- **Primary target**: Windows desktop (`bento::shell::desktop_window`, Window Model v2 `Target::Own`, `minSize: 820x540`, native hidden `48px` title bar, `--silent` OS autostart in tray, system tray + `on_reopen` + `restore_and_focus_window`, optional global summon hotkey, pointer + keyboard-first workflow).
- **Secondary compatibility**: macOS and Linux desktop builds compile cleanly and display a clear platform-support state explaining that NTFS MFT indexing via `gozd` is Windows-only.
- **Visual family**: Shares the `Bento` / `Wonton` / `Sundae` desktop family design language — quiet, high-contrast Light & Dark semantic tokens (`theme.json`), `0.5rem` (`8px`) base radius, crisp hairlines, stable alignment spines, and virtualized result rows (`list`) for zero-jank browsing across tens of thousands of instant file matches.

---

## 2. Design System & Semantic Tokens

All colors in presentation code are consumed strictly via `nsh_base::theme()` and `bento::ui` helpers. Zero raw `rgb(0x...)` or hex literals belong in `src/`.

| Role | Light (`theme.json`) | Dark (`theme.json`) | Usage |
|---|---|---|---|
| `background` / `foreground` | `#f8fafd` / `#1f1f1f` | `#0e1117` / `#e3e3e3` | Window root surface & primary copy |
| `sidebar` / `sidebar-foreground` | `#f0f4f9` / `#1f1f1f` | `#111620` / `#e3e3e3` | Title bar chrome & bottom status bar surface |
| `card` / `card-foreground` | `#ffffff` / `#1f1f1f` | `#151b26` / `#e3e3e3` | Search container, service onboarding card, list container |
| `popover` / `popover-foreground` | `#ffffff` / `#1f1f1f` | `#1b2230` / `#e3e3e3` | Modal dialogs, sort/syntax popovers, context menus, toast |
| `primary` / `primary-foreground` | `#1a73e8` / `#ffffff` | `#8ab4f8` / `#062e6f` | Primary CTA (Install/Start Service, Confirm), selected chip |
| `secondary` / `secondary-foreground` | `#e8eef7` / `#1f1f1f` | `#232d3f` / `#e3e3e3` | Secondary actions, hotkey keycap badges |
| `muted` / `muted-foreground` | `#f0f4f9` / `#444746` | `#1b2230` / `#9aa8be` | Subtle containers, parent directory paths, file metadata |
| `accent` / `accent-foreground` | `#d3e3fd` / `#041e49` | `#25344d` / `#d3e3fd` | Active result row selection, hover washes |
| `destructive` / `destructive-foreground` | `#b3261e` / `#ffffff` | `#f28b82` / `#0e1117` | Uninstall Service action, protocol/daemon errors |
| `success` | `#146c2e` | `#6dd58c` | Live daemon status, healthy indexed volume badge |
| `warning` | `#b06000` | `#fdd663` | Bootstrapping/rescanning progress, incomplete volume honesty notice |
| `info` | `#0b57d0` | `#7cacf8` | Informational hints and version indicators |
| `border` / `input` / `ring` | `#dbe3ef` / `#c4cfe0` / `#1a73e8` | `#2c374b` / `#36445c` / `#8ab4f8` | Hairlines, search input border, keyboard focus-visible rings |
| `scrim` | `#041e4970` | `#000000cc` | Modal dialog backdrop |

### Typography, Spacing & Alignment Scale
- **Hierarchy**:
  - Window title & brand lockup: `text_sm` Semibold (`theme().foreground`) + version pill (`text_xs`, `tabular_nums`)
  - Onboarding / Dialog title: `text_base` / `text_lg` Semibold
  - Search input & result filename: `text_sm` (`FontWeight::MEDIUM` for filename)
  - Directory path, sizes, timestamps, status bar: `text_xs`, `tabular_nums` for aligned sizes, dates, and entry counts, monospace for query syntax hints and global shortcut keycaps
- **Spacing**: 4pt grid (`gap_1`=4pt, `gap_2`=8pt, `gap_3`=12pt, `gap_4`=16pt, `p_5`=20pt). Sibling workspace bands (search bar, filter strip, table header, result rows, status bar) share a consistent `16pt` horizontal leading/trailing content inset spine (`px_4`).
- **Radii**: `theme().radius` (`8px` / `0.5rem`) on inputs, buttons, and menus; `radius + 4px` (`12px`) on onboarding/settings cards and dialogs; `999px` (`rounded_full`) exclusively on filter chip pills and status dots.
- **Density**: Compact desktop density (`32px`–`36px` virtualized result rows, `40px` hero search input, `28px` status bar, `32px` toolbar buttons).

---

## 3. Window & Screen Architecture

```text
+-----------------------------------------------------------------------------------+
| [logo-mark.svg] Ramen [v1.5.0]   [● Live · 1.24M items]   [⚙][ⓘ] | [S/L/D] [_][O][X] |  48px Hidden Title Bar
+-----------------------------------------------------------------------------------+
| [ 🔍 Search files, folders, or goz syntax (ext:rs size:>1mb)... ] [Aa] [Sort ▾]  |  Search Toolbar
| (All) (Folders) (Documents) (Images) (Videos) (Audio) (Archives) (Code) [Scope ×] |  Filter Chips
+-----------------------------------------------------------------------------------+
| Name                                      Path                    Size   Modified |  Column Header
+-----------------------------------------------------------------------------------+
| [📄] main.rs                              C:\my\AI\nsh\Ramen\src  4.2 KB 11/23 13 |
| [📁] assets                               C:\my\AI\nsh\Ramen         --  11/23 13 |  list
| [🖼] icon.png                             C:\my\AI\nsh\Ramen\ass 44.6 KB 11/23 13 |  (0-jank rows)
|  ...                                                                              |
+-----------------------------------------------------------------------------------+
| [●] Ready · C:\ D:\ · 1,248,910 indexed      Showing 2,000 of 14,320   Alt+Space |  28px Status Bar
+-----------------------------------------------------------------------------------+
  Alternate Workspace (when daemon unavailable):
    Service Onboarding Card (NotInstalled / Stopped / Disabled / VersionMismatch / Untrusted / Non-Windows)
  Overlays:
    Settings Dialog (Hotkey, Close Behavior, Service Mgmt) | Confirm Uninstall Service
    About / Update Dialog | Confirm Close Dialog | Context Menu | Notice Toast
```

### Core Surface Specifications

1. **Title Bar (`48px` hidden native bar via `bento::shell::title_bar_shell`)**:
   - Left: `logo-mark.svg` (`22px`), `Ramen`, clickable `v1.5.0` badge opening About.
   - Center: Compact daemon health pill (`Live`, `Bootstrapping`, or `Offline`) showing live state via icon/dot + explicit text (never color alone).
   - Right: `bento::shell::title_bar_right_with_theme` hosting Settings icon button, About icon button, `toolbar_separator()`, and `System / Light / Dark` theme segmented switcher at the far right before native window captions.

2. **Search Bar**:
   - Prominent single-line `search_input` (`40px` height) with `auto_focus(true)` and `select_text_on_focus(true)` so window open or global hotkey summon (`Alt+Space` when enabled) lets users type-replace immediately.
   - Trailing inline controls inside or aligned beside the input:
     - Clear (`×`) button when query is non-empty.
     - Case-sensitivity toggle (`Aa` — `match_case`), with persistent `selected` fill.
     - Sort mode menu/cycle (`Name`, `Path`, `Size`, `Date Modified` + `Asc`/`Desc` direction).
     - Subtle syntax help trigger (`?`) opening the `goz` query syntax reference modal (`modal_dialog`, documenting `*.rs`, `folder:`, `ext:pdf;docx`, `size:>10mb`, `dm:today`, `regex:`, `!exclude`, `C:\path\`). Clicking any example atomically updates the query, closes the modal, dispatches an immediate search, and focuses the search input with the caret at the end.
   - Keystroke updates bump an atomic query generation counter and dispatch via `SearchEngine` on a dedicated worker thread, cancelling obsolete pending requests so typing stays instantaneous.

3. **Filter Chips Row**:
   - Single horizontal row of `bento::ui::filter_chip` pills for `FileCategory`:
     `All`, `Folders`, `Documents`, `Images`, `Videos`, `Audio`, `Archives`, `Code`.
   - Active chip uses persistent `selected` semantic styling (`theme().primary` / `theme().primary_foreground` or `accent`); pressing the active non-`All` chip toggles back to `All`.
   - Optional active folder scope pill (`in C:\Projects ×`) when scoped, allowing one-click scope clearing.

4. **Result Rows (`list`)**:
   - Uses NSH `list` with fixed row height (`34px`) and zero per-row local signals so rendering 2,000+ streamed rows causes zero frame drops.
   - Four aligned lanes matching the column header spine:
     1. **Name lane** (`flex_2`, `min_w_0`): Fixed `20px` icon slot (`FileIconKind` mapped to `bento::ui::icons`) + single-line truncated filename.
     2. **Path lane** (`flex_3`, `min_w_0`): Single-line truncated parent directory path in `theme().muted_foreground`.
     3. **Size lane** (`w_24`, right-aligned, `tabular_nums`): Human-readable byte size (`B`, `KB`, `MB`, `GB`) or `—` when unavailable/folder unindexed.
     4. **Modified lane** (`w_36`, right-aligned, `tabular_nums`): Formatted local timestamp from Windows `FILETIME` (`mtime_ft`).
   - Row states:
     - **Rest**: Transparent on `theme().background` / `card`.
     - **Hover**: Subtle `theme().muted` wash across full row bounds (rows never scale).
     - **Pressed**: Slightly deeper `theme().accent` wash.
     - **Selected**: Persistent `theme().accent` fill with `theme().accent_foreground` (navigable with `Up`/`Down`/`PageUp`/`PageDown`/`Home`/`End`).
   - Interactions: Double-click or `Enter` launches the file/folder via `bento::shell::open_local_file` / `open_directory`; right-click opens a native `ContextMenu` (`Open`, `Reveal in Explorer`, `Copy Full Path`, `Copy Parent Path`, `Scope to Folder`).

5. **Service Onboarding / Recovery Card**:
   - Shown automatically in place of empty results whenever `gozd` is not ready (`NotInstalled`, `Stopped`, `Disabled`, `VersionMismatch`, `Untrusted`, or non-Windows OS).
   - Centered `bento::ui::card` (`max-w-[480px]`, `p-6`, `gap-4`):
     - Header icon + clear state title (e.g., `"Install Search Service"`, `"Search Service Stopped"`, `"Upgrade Search Service to v0.7.2"`).
     - Concise 1–2 sentence explanation of why elevation/service is needed (NTFS MFT + USN journal access via `gozd v0.7.2` installed to `Program Files\goz\gozd.exe`, verified by SHA-256).
     - Primary button (`Install & Start Service` / `Start Service` / `Upgrade Service`) uses `bento::ui::action_busy` (disabled + screen-reader busy state with inline progress label) while downloading, verifying SHA-256, or awaiting UAC elevation.
     - Retry / Refresh Status secondary button and clear inline error text if UAC is cancelled or network download fails.

6. **Dialogs (`dialogs.rs`)**:
   - **Settings Dialog** (`modal_dialog`, `width: 520px`, sections via `bento::ui::settings::{section_title_with_icon, setting_row, close_behavior_selector}`):
     - Global Hotkey section: Toggle switch + shortcut input field + live `HotkeyStatus` badge (`Registered`, `Conflict`, `Invalid`, `Disabled`).
     - Window & Tray section: Close behavior segmented selector (`Ask`, `Minimize to Tray`, `Exit`) and `goz` Watch auto-refresh toggle switch.
     - Background Index Service (`gozd v0.7.2`) section: Service state badge, `Start` / `Install or Repair` button, and destructive `Uninstall Service…` button (opens `Confirm Uninstall` dialog).
   - **Confirm Uninstall Service** (`confirm_dialog`): Names `goz` Windows service and `Program Files\goz\gozd.exe`; `Cancel` + destructive `Uninstall`.
   - **Syntax Help** (`modal_dialog`), **Confirm Close** (`bento::shell::confirm_close_dialog`), & **About / Update** (`bento::updater::about_dialog` + `trigger_update_check`).

7. **Bottom Status Bar (`28px` height)**:
   - Full-width footer strip (`theme().sidebar` background, `1px` top `theme().border`, `px_4`).
   - Left: Service & volume state (`Live · C:\, D:\ · 1,248,910 entries`), or warning pill (`Indexing in progress — results may be incomplete`) whenever `QueryResults::volumes_incomplete` or `DaemonStatus::volumes_incomplete` is `true` (honesty bit).
   - Right: Match count (`tabular_nums`, e.g., `1,420 items` or `Top 2,000 of 18,900`), `metadata_pending` indicator if sizes/dates are still enriching, and active global hotkey hint (`Alt+Space`).

---

## 4. Motion 2.0 Contract, Component Audit & Motion Inventory

### Motion 2.0 Presets & Legacy Bridge
Per [`BENTO_2_MOTION_PLAN.md`](../BENTO_2_MOTION_PLAN.md) §03, Ramen consumes Bento Motion 2.0 semantic presets by interaction purpose while legacy constants (`MOTION_INSTANT_MS=120`, `MOTION_FAST_MS=150`, `MOTION_BASE_MS=240`, `MOTION_SLOW_MS=360`) remain bridged during migration:

| Code | Preset | Duration / Tool | Ramen Usage |
|---|---|---|---|
| `I` | 即时 (Instant) | `0ms` | Focus ring (`focus_ring`), disabled/busy lock, row selection, live counts/status ticks |
| `P` | 按压 (Press) | `80ms` press / `120ms` release | Standalone buttons (`action*`), filter chips, `Aa`/`?` buttons (`0.97`/`0.95` scale; rows/inputs/window buttons never scale) |
| `H` | 悬停 (Hover) | `120ms` ease-out | Button, chip, row, sort header, and menu item background/foreground wash |
| `G` | 替换 (Cross-fade) | `150ms` | Clear (`×`) button slot, `Aa`/`?` selected state, sort direction icon, status badge tone/label swap, busy indicator swap |
| `S` | 选择 (Selection) | `180ms` ease-in-out | Title-bar theme segmented indicator (`System`/`Light`/`Dark`), `close_behavior_selector`, `toggle_switch` thumb |
| `O` | 浮层 (Overlay) | `200ms` in / `140ms` out | `modal_dialog`, `confirm_dialog`, `about_dialog`, `confirm_close_dialog`, `hint_tooltip`, `popup_menu_at`, `NoticeCenter` toast |
| `L` | 局部布局 (Layout) | `220ms` | Conditional banners (`version_mismatch_banner`, `query_error_banner`), `scope_pill`, onboarding/error inline boxes (never wrapping `list` scroll or continuous window resize) |
| `N` | 导航 (Navigation) | `260ms` | Workspace swap between `onboarding_view` and `results_surface` (skipped on initial mount) |
| `B` | 忙碌 (Busy) | ~`1s`/cycle | Refresh icon spin while `Connecting`/`service_action_busy`, `action_busy` label swap; stops when offscreen/complete/reduced |
| `X` / `D` | 共享元素 / 拖放 | N/A | Ramen has no shared-element hero transitions or drag-reorder lists |

- **Reduced Motion (`reduce_motion()`)**: All transforms, scales, displacements, and continuous spinner loops collapse to `I` (instant final state) with static status text/selection preserved.

### Component Audit & Ledger (M4 Verified)

Disposition tags: `reuse` (consume shared `bento::ui`/`bento::shell`/`bento::updater` directly), `migrate` (Ramen wrapper or direct `nsh_base` call aligned with Bento 2.0 tokens/presets in M4), `keep` (Ramen domain-specific layout/behavior built on NSH/Bento), `n/a` (non-rendering API).

| 组件 ID | 导出名 / 调用点 | 使用页 / 文件 | 变体与直接 NSH 调用 | 状态（含减弱/键盘/回收） | 负责人 | 证据 | 结论 |
|---|---|---|---|---|---|---|---|
| K01 | `bento::shell::desktop_window`, `title_bar_*`, `about_icon_button`, `bind_close_handler`, `remember_window_placement`, `restore_and_focus_window`, `save_window_placement`, `register_quit_cleanup`, `autostart_tray_item`, `close_behavior_submenu`, `toggle_window_fullscreen` | `src/lib.rs`, `src/shell.rs` | 48pt 隐藏标题栏、`Target::Own`、`nsh_core::element::desktop::{current_window,on_reopen,quit,set_tray,tray,MenuItem}` | 正常/最小化/全屏(`Alt+Enter`)/关闭确认/无声启动托盘/`SurfaceRole::Base` | `ramen-m4` | `tests/screen.rs::app_shell_renders_*`, `silent_autostart_*`, `tray_menu_*` | 已完成 M4 (`reuse` 壳层) |
| K01-KEY | `bento::keymap::{DesktopKeymap, bind_desktop_keymap, KeymapRegistry}`, `store::{desktop_keymap, rebind_desktop_shortcut, ...}`, `settings_keymap_section` | `src/store/keymap.rs`, `src/shell.rs`, `src/dialogs.rs` | 6 动作(`app.settings`, `search.focus`, `app.refresh`, `navigation.back`, `window.fullscreen` `Alt+Enter`, `search.syntax_help`)；独立持久化 `ramen.keymap.v1` | `When::Auto` IME 保护、弹窗隔离、录制隔离、禁用 `F11`、冲突替换与全部恢复 | `ramen-m4` | `store::tests::ramen_keymap_*`, `tests/screen.rs::desktop_keymap_shortcuts_*` | 已完成 M4（桌面 Keymap 试点落地） |
| C01/C02 | `bento::hotkey::{bind_global_hotkey, toggle_window_visibility}`, `bento::ui::{hotkey_editor, hotkey_badge}`, `clickable_hotkey_badge` | `src/shell.rs`, `src/dialogs.rs`, `src/ui/components.rs` | 预设+自定义录入+状态栏胶囊；`clickable_hotkey_badge` 使用 `RadiusTier::Full` + `H`/`P` | `Registered`/`Conflict`/`Invalid`/`Disabled`、`Esc` 取消、`is_reduced_motion()` 响应、`focus_ring` | `ramen-m4` | `tests/screen.rs::seeded_search_*` | 已完成 M4 (`reuse` + `migrate` `H`/`P`) |
| A01/A02 | `bento::ui::{action, action_busy, action_disabled, action_sm, action_sm_disabled, icon_action, icon_action_with_tip, icon_action_spinning_with_tip}` | `src/shell.rs`, `src/dialogs.rs`, `src/views/{onboarding,search}.rs`, `src/ui/components.rs` | `Primary`/`Secondary`/`Destructive`/`Ghost`、`IconKind::Secondary`/`Subtle` | 默认/悬停(`H`)/按下(`P`)/忙碌(`B`)/禁用、`accessibility_label`、减弱静态 | `ramen-m4` | `tests/screen.rs::app_shell_*`, `runtime_reduce_motion_*` | 已完成 M4 (`reuse` Bento 2.0) |
| A04 | `bento::ui::hint_tooltip` | `src/dialogs.rs`, `src/ui/components.rs` | 卷路径截断提示、工具栏(含动态快捷键提示)/热键胶囊 | 悬停 400ms 延迟 `O`、键盘焦点不阻塞 | `ramen-m4` | `tests/screen.rs::settings_volume_long_path_*` | 已完成 M4 (`reuse`) |
| B02/A02 | `crate::ui::search_toolbar_input` (`input()` + 共享 `toolbar_toggle_button` (`Aa` / `?`) + 固定 26pt 清空槽) | `src/ui/components.rs`, `src/views/search.rs` | `SurfaceRole::Raised`/`BorderRole::Strong`/`RadiusTier::Md`、`toolbar_toggle_button` 统一 `Aa`/`?` | `auto_focus(true)`、`select_text_on_focus(true)`、IME `When::Auto`、固定槽清空(`G`)、响应式 `H`/`P` | `ramen-m4` | `tests/screen.rs::desktop_keymap_*`, `seeded_search_*` | 已完成 M4 (`migrate` 到 Bento 2.0 角色与动效) |
| E03 | `bento::ui::filter_chip`, `crate::ui::scope_pill` | `src/views/search.rs`, `src/ui/components.rs` | 8 类文件过滤芯片 + 目录作用域胶囊（`RadiusTier::Full` + `ControlRole::Selected`） | 选中态切换、非 `All` 再点复位、`L` 清除过渡、`is_reduced_motion()`、`focus_ring` | `ramen-m4` | `tests/screen.rs::seeded_search_*`, `escape_dismisses_*` | 已完成 M4 (`reuse` + `migrate`) |
| K03 | `results_table_header` (`table_header_bar` + `sort_header_cell`), `list()` + `result_row` (`table_row_shell`) | `src/views/search.rs`, `src/ui/components.rs` | 4 列对齐表头、NSH `list()`、`table_row_shell` 34pt 行高、`ImageSrc::svg_markup`、行内 `icon_action` ×3 | 行内零局部 `Signal`、零逐行缩放/入场动画、区分 hover(`SurfaceRole::Inset`)/selected(`ControlRole::Selected`)/focus(`focus_ring`)、`tabular_nums` | `ramen-m4` | `tests/screen.rs::large_dataset_fast_typing_*`, `virtual_list_scrolls_*` | 已完成 M4 (`migrate` 到 `table_header_bar` / `table_row_shell`) |
| D01/D02 | `show_row_context_menu` (`popup_menu_at`, `MenuItem`) | `src/ui/components.rs` | 桌面原生坐标弹出（6 项 + 分割线） | 右键定位弹出、键盘导航、`Esc` 关闭 | `ramen-m4` | `tests/screen.rs::seeded_search_*` | 已完成 M4 (`keep` 原生坐标弹出) |
| I04/I05 | `bento::ui::{status_badge, empty_state}`, `inline_notice_banner`, `onboarding_view` (`_card` 系列) | `src/views/{search,onboarding}.rs`, `src/ui/components.rs` | `ValueTone::{Ok,Warn,Bad,Info,Neutral}` (`surface_color`/`foreground_color`)、`status/*` 双通道图标+文字 | 连接中/离线/未授信/错误卡片、`N` 工作区切换、`L` 横幅布局、减弱静态 | `ramen-m4` | `tests/screen.rs::offline_onboarding_*`, `seeded_search_*` | 已完成 M4 (`reuse` + `migrate` 语义色) |
| I01/I02/I03/G01/G03/B06 | `bento::ui::{card, divider, meta_row, section_title_with_icon, setting_row, close_behavior_selector, toggle_switch, text_field_reactive}` | `src/dialogs.rs`, `src/views/onboarding.rs` | 设置弹窗卡片、Keymap 改绑行、分卷行列表（`dynamic` 渲染）、服务内存元信息 | 分卷路径 `max_w(200)` 截断、开关 `S`、单选 `S` | `ramen-m4` | `tests/screen.rs::app_shell_*`, `settings_volume_long_path_*` | 已完成 M4 (`reuse`) |
| I07 | `bento::ui::{modal_dialog, confirm_dialog}`, `bento::shell::confirm_close_dialog`, `bento::updater::about_dialog` | `src/dialogs.rs`, `src/shell.rs` | 设置弹窗、语法速查弹窗、卸载确认框、关闭确认框、关于/更新弹窗 | 遮罩+居中浮层 `O`、嵌套弹窗仅顶层响应 `Esc`、Keymap 弹窗隔离 | `ramen-m4` | `tests/screen.rs::escape_dismisses_nested_*`, `desktop_keymap_*` | 已完成 M4 (`reuse`) |
| I09 | `bento::shell::NoticeCenter` | `src/shell.rs`, `src/store/prefs.rs` | 复制成功/失败、服务操作反馈、Keymap 重置提示、更新提示 | `O` 浮层入退、`3s`/`6s` 自动消失、悬停暂停、`any_dialog_open` 时隐藏 | `ramen-m4` | `tests/screen.rs::seeded_search_*`, `large_dataset_*` | 已完成 M4 (`reuse`) |
| J01 | `crate::ui::icons::{brand_mark, tray_icon_src, file_icon_markup, file_icon_color}` | `src/ui/icons.rs`, `src/shell.rs`, `src/ui/components.rs` | `bento::ui::icons::brand_mark_svg` + `CachedTrayIcon` + 文件分类图标映射 | 亮/暗主题适配、选中态反色、托盘图标静态 | `ramen-m4` | `tests/screen.rs::app_shell_*` | 已完成 M4 (`keep`) |
| — | `set_clipboard_text`, `Storage` | `src/store/{actions,prefs,keymap}.rs` | 系统剪贴板写入 (`Answer<ClipboardWrite>`) 与 `ramen.prefs.v1` / `ramen.keymap.v1` 持久化 | 异步结果 toast 反馈、向后兼容既有配置 | `ramen-m4` | `store::tests::ramen_prefs_*`, `ramen_keymap_*` | `n/a` (非绘制系统服务) |

### Per-Screen Motion Inventory (All Screens, Dialogs & Overlays)

| 页面 / 浮层 | 触发 → 终态 | 工具 / 预设 | 减弱与中断规则 | 键盘 / 返回路径 | 平台 / 主题 / 语言 | 状态 |
|---|---|---|---|---|---|---|
| **Title Bar (`shell.rs`)** | 主题切换 (`System`/`Light`/`Dark`)；`gozd` 状态徽标更新；刷新旋转 | `title_bar_right_with_theme` (`S`)；状态文本/徽标 (`I`/`G`)；`icon_action_spinning_with_tip` (`B`) | 主题切换仅做内容 `I` 切换；计数更新全程 `I` 且 `tabular_nums` 防抖动；`is_reduced_motion()` 下刷新图标停转 | Tab 遍历图标与分段开关；`app.settings` (`Ctrl+,`) 开设置、`app.refresh` (`Ctrl+R`) 刷新 | Windows / 浅深 / zh-CN | 已验证 (`app_shell_renders_*`, `runtime_reduce_motion_*`) |
| **Search Toolbar (`views/search.rs`, `components.rs`)** | 输入框获焦边框高亮；固定 26pt 槽清空 `×`；`Aa`/`?` 选中切换 | `focus_within` + `BorderRole::Focus` (`H`)；固定槽 `when` (`G`)；`toolbar_toggle_button` (`H`/`P`) | 获焦即刻；快速输入不排队；`is_reduced_motion()` 实时取消按压缩放并归零过渡时长 | 启动 `auto_focus`；`search.focus` (`Ctrl+F`) / `Ctrl+L` 聚焦全选；`When::Auto` 保护 IME 组合；`Esc` 清空非空查询 | Windows / 浅深 / zh-CN | 已验证 (`desktop_keymap_*`, `large_dataset_*`) |
| **Filter Chips & Scope Pill (`views/search.rs`)** | 切换 8 类芯片（再点非 `All` 复位）；目录范围显隐 `scope_pill` | `filter_chip` (`H`/`P`/`G`)；`scope_pill` (`L` + `H`/`P`) | 连点芯片最后目标胜出并立即提交查询；`is_reduced_motion()` 下无按压缩放且 `L` 跳过 | 芯片 `focus_ring` + Space/Enter；`navigation.back` (`Alt+Left`) 或末级 `Esc` 清除 `scope` | Windows / 浅深 / zh-CN | 已验证 (`seeded_search_*`, `escape_dismisses_*`) |
| **Notices & Status Banners (`views/search.rs`)** | `version_mismatch_banner` / `query_error_banner` 出现与收起；底部状态栏统计刷新 | `inline_notice_banner` (`L` + `ValueTone` 语义色)；状态栏 (`I`，`tabular_nums`) | 状态栏数值/索引中图标+文字禁用动画；横幅开关连续触发不阻塞搜索输入；`is_reduced_motion()` 即时显隐 | 横幅动作按钮 (`升级`/`清空搜索`) 键盘可达 | Windows / 浅深 / zh-CN | 已验证 (`seeded_search_*`, `runtime_reduce_motion_*`) |
| **Results List & Header (`views/search.rs`, `components.rs`)** | 排序表头切换方向；`list()` 滚动复用与选中行高亮；右键/快捷操作触发 | `table_header_bar` + `sort_header_cell` (`H`)；`table_row_shell` (`H`/`I`，绝不缩放)；`scroll_to_index` | 1,000 条快输→排序→键盘跳末尾→复制通过：打字/排序/刷新零逐行入场动画；零行内信号；`is_reduced_motion()` 瞬切洗色 | `Up`/`Down`/`PageUp`/`PageDown`/`Home`/`End` 移动并锚定滚动；`Enter` 打开；`Mod+Enter` 定位；`Mod+C` 复制路径；`Esc` 清除选中 | Windows / 浅深 / zh-CN | 已验证 (`large_dataset_fast_typing_*`, `virtual_list_scrolls_*`) |
| **Row Context Menu (`components.rs`)** | 右键结果行弹出 6 项操作菜单并选定执行 | `popup_menu_at` (`O`) | 指针位置翻转防裁切；点击外部或 `Esc` 立即收起且不阻塞后续键盘输入 | 上下方向键选择、Enter 执行、`Esc` 关闭菜单并保持窗口焦点 | Windows / 浅深 / zh-CN | 已验证 (`seeded_search_*`) |
| **Service Onboarding (`views/onboarding.rs`)** | `Connecting` / `Offline(*)` / `Untrusted` / `Error` ↔ `results_surface` 切换；安装/启动按钮忙碌 | `N` (`NAVIGATION_MS=260ms`, `8pt` 位移, 首次挂载跳过)；`action_busy` (`G`→`B`→`G`)；Inline 进度/错误条 | 首次挂载跳过 `N`；UAC 取消/失败立即恢复按钮可用并显示双通道错误；`is_reduced_motion()` 瞬切 | Tab 遍历主操作、`重新检测`、`打开服务设置…`；`Mod+,` 可直接开设置 | Windows / 浅深 / zh-CN | 已验证 (`offline_onboarding_*`, `runtime_reduce_motion_*`) |
| **Settings, Keymap & Service Dialog (`dialogs.rs`)** | 从标题栏/托盘/状态栏/`Mod+,` 打开；全局热键 + Desktop Keymap 改绑/冲突/重置；关闭行为与服务管理 | `modal_dialog` (`O`)；`hotkey_editor`；`settings_keymap_section` (`recording` 隔离)；`close_behavior_selector` (`S`)；`toggle_switch` (`S`) | 录入/改绑快捷键屏蔽应用全局 Keymap，`Esc` 取消改绑不误关设置窗；拒绝 `F11` 等保留键；`is_reduced_motion()` 下浮层与滑块即时到位 | `Mod+,` 打开；`Esc` 先退出录制再关闭顶层弹窗；弹窗期间隔离 `Alt+Left`/`Ctrl+R` 等背景命令 | Windows / 浅深 / zh-CN | 已验证 (`desktop_keymap_*`, `app_shell_*`, `settings_volume_long_path_*`) |
| **Syntax Help Dialog (`dialogs.rs`)** | 点击 `?` 或 `Mod+/` 打开；点击示例（如 `*.rs`）填入查询、关窗、聚焦搜索框末尾 | `modal_dialog` (`O`)；`action_sm` (`H`/`P`) | 点击示例先提交 `apply_syntax_example` 再聚焦选区末尾；`is_reduced_motion()` 即时开关 | `Mod+/` 切换；Tab 遍历 8 个示例；`Esc` 优先关闭速查窗 | Windows / 浅深 / zh-CN | 已验证 (`syntax_help_click_*`, `desktop_keymap_*`) |
| **Confirm Uninstall & Confirm Close (`dialogs.rs`, `shell.rs`)** | 在设置中点 `卸载服务…` 或关闭行为为 `Ask` 时点窗口关闭 | `confirm_dialog` / `confirm_close_dialog` (`O`) | 嵌套时仅顶层确认窗响应 `Esc`（不穿透关底下的设置窗）；退场立即停止重复提交 | 默认安全焦点；`Esc` / `取消` 仅关闭顶层确认框 | Windows / 浅深 / zh-CN | 已验证 (`escape_dismisses_nested_*`) |
| **About & Update Dialog (`dialogs.rs`)** | 点击品牌徽标/关于按钮/托盘菜单；检查 GitHub Releases 更新 | `bento::updater::about_dialog` (`O`/`G`/`B`) | 关闭弹窗不取消后台更新状态更新；`is_reduced_motion()` 禁用脉冲/转圈 | `Esc` 或 `关闭` 退出 | Windows / 浅深 / zh-CN | 已验证 (`app_shell_renders_*`) |
| **Notice Toast & Tray (`shell.rs`, `prefs.rs`)** | 复制路径/服务成功/失败/Keymap 重置弹出底部 toast；托盘单击/菜单显隐与退出 | `NoticeCenter` (`O` + `L` 队列)；托盘 (`I`) | 任意弹窗打开时隐藏 toast 不抢焦点；`DaemonStatus` 高频刷新不重建托盘菜单导致句柄失效 | Alt+Space / 托盘唤醒窗口并聚焦搜索框；`Esc` 末级隐藏到托盘（`Tray` 模式） | Windows / 浅深 / zh-CN | 已验证 (`tray_menu_autostart_*`, `large_dataset_*`) |

### §06 Ramen Acceptance Scenario (M4 Verified)
- **Dataset & flow**: `1,000` seeded items — rapid typing (`alpha`) → column sort toggle (`按大小排序` desc/asc) → keyboard jump to bottom (`End` / `Home`) → copy path (`Mod+C` -> `NoticeCenter` toast), plus `DesktopKeymap` (`Ctrl+F`, `Ctrl+,`, `Ctrl+R`, `Alt+Left`, `Alt+Enter`, `Ctrl+/`, `When::Auto` IME, modal/recording isolation, `F11` rejection, conflict replacement, JSON persistence, reset) and runtime `is_reduced_motion()` + Dark/Light + long-copy truncation verified in `tests/screen.rs`.

---

## 5. Accessibility & Keyboard Contract

- Every interactive control uses semantic `bento::ui` wrappers built on `nsh_base` (`button()`, `input()`, `checkbox()`, `switch()`, `radio_option()`, `menu()`, `context_menu()`).
- Every icon-only button (`Settings`, `About`, `Theme System/Light/Dark`, `Clear Search`, `Syntax Help`, `Close Dialog`) carries an explicit `accessibility_label`.
- Complete keyboard operation without mouse:
  - **Global hotkey** (configurable via `bento::hotkey`, default disabled or `Alt+Space` when enabled): Summons/focuses Ramen window and focuses search input.
  - `Ctrl+F` / `/`: Focus search input and select current query text.
  - `Down` / `Up` / `PageDown` / `PageUp`: Move selected result row inside `list` (keeping selection visible in scroll viewport).
  - `Enter`: Open currently selected file or folder (when focus is in search box or results list).
  - `Ctrl+Enter` / `Ctrl+Shift+E`: Reveal currently selected item in Windows Explorer (`bento::shell::reveal_in_file_manager`).
  - `Ctrl+C`: Copy selected item's full path to clipboard (when not selecting text inside input) and show brief `NoticeToast`.
  - `Ctrl+,`: Open Settings dialog.
  - `Escape`: Dismiss topmost open dialog/popover -> clear search query if non-empty -> hide window to tray (if tray close behavior active).
- Status is never conveyed by color alone: every daemon/volume state pairs semantic color with explicit readable text (`Live`, `Bootstrapping`, `Rescanning`, `Stopped`, `Not Installed`, `Untrusted`, `Incomplete index`).
