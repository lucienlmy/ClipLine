# ClipLine 开发交接说明

给接手开发的人（或新开的 AI 会话）快速上手用。用户可见的说明在 `使用说明.md`，更新历史在 `CHANGELOG.md`（中文）/ `CHANGELOG.en.md`（英文），GitHub 发布页的说明在 `RELEASE_NOTES.md`。

## 结构
- `src-tauri/`：Rust（Tauri v2）。
  - `main.rs`：命令、窗口、托盘、设置（`Settings` 带 `#[serde(default)]`，新字段必须给默认值；快捷键 `hotkey_shot`、`hotkey_collage` 可为空，设置页录制时按 Backspace 清除）、光标线程（顶边悬停、拖文件到顶部接住、自动收起）、文件夹监听。顶边只有设置 `hover_from`～`hover_to`（屏宽百分比，默认 8～92，`hover_span` 校正为 0～100 且至少宽 10）这一段触发，悬停和拖文件接住都按 `hover_range` 算；两副绳以这段的中点为界。设置页的范围条是 `settings.js` 的 `hoverSpan`。触发方式 `hover_mode`：`dwell`（停 `dwell_ms`）/ `slide`（v1.18.0）——光标线程里的 `slide = (起点在左段, 起点 x, 屏左边)`：在范围内碰到顶边（y ≤ top+1）开始，按离起点的**净距离**达到 `slide_pct`（10～50，默认 20，`slide_pct()` 夹住）% 屏宽放绳，绳子由起点所在段决定（翻转键在放绳那一刻判断）；离开顶边超过约 3 像素（按缩放）或换了显示器就作废。`hover_skip_fullscreen`（默认开）：开始停留 / 滑行前问 `edge::foreground_fullscreen`，前台窗口盖满整块屏且不是最大化时不触发（跳过本进程、桌面 Progman/WorkerW、任务栏）。只管悬停，拖文件接住、快捷键、托盘不受影响。托盘「暂停顶边呼出」（`togglehover`，CheckMenuItem）直接改 `hover_enabled` 并保存，发 `settings:hover` 让开着的设置页同步。
  - `native.rs`：剪贴板（arboard / clipboard-win）、光标、粘贴回原应用、图片卡保存 `save_rgba_card`。监听线程每 300 ms 只读 `GetClipboardSequenceNumber`，变了先记下来源（`privacy::source`），下一拍序号没再变才打开剪贴板读（应用常分几步写入）；读之前过 `privacy` 两道关。
  - `privacy.rs`：不记录的复制。`marked_secret`：剪贴板上有 `ExcludeClipboardContentFromMonitorProcessing` / `Clipboard Viewer Ignore`，或 `CanIncludeInClipboardHistory` = 0（密码管理器会放），设置 `clip_skip_secret`。`blocked_app`：设置 `clip_ignore_apps`（每行一个）和来源窗口（前台窗口 + 剪贴板所有者；所有者是本进程时不拦）的进程名、exe 的 FileDescription / ProductName、窗口标题比对——`matches` 是纯字符串逻辑，带单元测试；标题只认整句或「 - 应用名」这种位置，免得「微信」拦掉「微信公众平台 - Chrome」。`running_apps` 给设置页的「从打开的窗口中添加」。规则由 `apply_settings_to_state` 推给 `set_rules`。
  - `winx.rs`：低级鼠标钩子、自研 OLE 拖出（文字卡：资源管理器得到文件 / 其它应用得到文字；文件卡：shell 数据对象）、自研拖入目标（替代 wry 失效的那个）、资源管理器选中项兜底、诊断日志 `dlog`。
  - `shot.rs`：GDI 截全虚拟屏、Windows 自带 OCR（Windows.Media.Ocr）。截屏前先用 `window_rects` 记下可见顶层窗口（`EnumWindows` 的 z 序，前面的在前；跳过最小化、cloaked、点击穿透的窗口和桌面 Progman/WorkerW；矩形取 DWM 的 `EXTENDED_FRAME_BOUNDS`，不含阴影），存进 `Capture.wins`。截图界面**每块显示器一个窗口**（标签 `shot-0`、`shot-1`…，`SHOT_MONS` 记着每个窗口在整张截图里的区域 `[x,y,w,h]`；`close_shot` 一次关掉全部，任何一个被关掉也会连带全关）。`get_shot_region` / `get_shot_image` / `get_shot_windows` 都按调用窗口的标签取自己那一块；`get_shot_windows` 把窗口矩形换成这块屏的坐标、末尾补上这块屏本身，供选区吸附；页面调 `shot_patch` / `finish_shot` 时加上区域偏移换回整张截图的坐标。各屏之间用 `shot:sync` 事件同步：开始框选时通知别的屏取消选区，取色模式也一起开关；鼠标移进哪块屏就 `shot_focus` 把键盘焦点给它。`shot_patch` 给取色放大镜返回原始像素（背景图是 JPEG，颜色不准，取色一律问 Rust）；`finish_color` 复制 `#RRGGBB` 并发一张文字卡（前端 `classify` 认成颜色卡）。
  - `edge.rs`（v1.18.0）：`foreground_fullscreen` 和滑行提示细线。细线是原生分层窗口（`WS_EX_LAYERED | TRANSPARENT | TOPMOST | TOOLWINDOW | NOACTIVATE`，不开 WebView），在自己的线程和消息循环里，首次 `show` 时才创建；光标线程只调 `edge::show(Hint{x0, x, target, top, scale})` / `edge::hide()`（状态没变不发消息）。品红色键透明 + 整体 alpha 235，GDI `FillRect` 画：起点到刻度的细轨（强调色掺白）、起点到光标的粗条、刻度。滑出 3% 屏宽才显示。颜色由 `apply_settings_to_state` 按 `accent_rgb`（和 `shot.html` 的 `ACCENTS` 同一张表）设置。
  - `display.rs`：显示器列表（Win32 `EnumDisplayMonitors` + `GetDpiForMonitor`，缓存 1 秒，插拔后自动更新）、系统界面语言。`main.rs` 里 `target_monitor` 按设置 `line_display`（`cursor` / `primary` / 设备名如 `\\.\DISPLAY2`）选屏，`fit_line_to` 按那块屏的缩放重算绳子尺寸，`place_window` 先移位再改尺寸再移位（跨缩放比例移动时 Windows 会先自动缩放一次）。提醒 / 更新卡片用 `place_corner_card` 放在同一块屏右下角。
  - 更新历史：`get_changelog(lang)` 用 `include_str!` 把仓库根目录的 `CHANGELOG.md` / `CHANGELOG.en.md` 编进 exe（离线可看，改了要重新编译）。启动时 `note_version_seen` 比较设置里的 `seen_version` 和当前版本：新装（没有 settings.json 也没有 data.json）不弹，降级不弹，`seen_version` 为空（v1.7.0 之前存的设置）算升级；需要弹时约 2.5 秒后开 `news.html`（标签 `news`，右下角）。「全部更新历史」走 `open_changelog`：设置窗口已开就发 `settings:goto`，没开就先记在 `SETTINGS_GOTO`，`settings.js` 启动时用 `settings_goto` 取走。
  - **单实例**：`tauri-plugin-single-instance` 在 `main()` 里第一个注册（按 identifier `com.clipline.app` 互斥，安装版和便携版也互斥）。第二个进程直接退出，已在运行的进程在回调里 `drop_line(Clipboard)` 并发 `app:again`，`app.js` 提示「已在运行」。自动更新带 `--after-update <pid>` 启动的新版，`update::on_startup` 会在插件初始化之前先等旧进程退出（最多 15 秒），所以不会被当成第二个实例。
  - `update.rs`：检查更新。用系统的 `URLDownloadToFileW` 访问 GitHub API（`releases/latest`）和下载安装文件，不引入 TLS 库，走系统代理；状态集中在 `STATUS`，每次变化由 `main.rs` 广播 `update:status`，`update.html` 负责显示。
- **钉到桌面**（`main.rs` 的 `open_pin`、`src/pinwin.js`、`pin.html` / `pinnote.html`、`app.js` 的「desktop pins」一节）：每个钉住的窗口标签 `pin<毫秒>`，内容由 `PIN_SPECS`（标签 → spec）交给页面，`get_pin` 取：`{kind:"image", path, w, h}` 走 `pin.html`，`{kind:"text", text, ref}` / `{kind:"note", ref}` 走 `pinnote.html`；spec 里 Rust 另加 `top`，按存下的位置还原时再加 `restored`（图片窗口据此不按原图尺寸重设大小）。`pin_image`（图片预览、截图「钉在桌面」）也走 `open_pin`。清单存在 `data.json` 的 `state.desk`（`[{id: 标签, spec, x, y, w, h, top}]`，物理像素），由绳子窗口维护；窗口自己用 `pinwin.js` 报告：`pin:hello`（打开，不在清单里就加上——所以 Rust 直接打开的钉图也会被记住）、`pin:geom`（移动 / 改大小 / 切置顶，400 ms 合并）、`pin:bye`（用户关掉，删掉）。**用户关闭一律走 `PW.close()`**；程序退出时窗口直接销毁、不发 `bye`，所以重启能还原。启动时 `restoreDesk` 逐个 `open_pin(label, geom)`，位置已不在任何显示器上就居中，图片文件没了就删掉这条；还原时不抢焦点。文字卡是快照（存 `text`），便签是活的：`save()` 末尾 `syncPins()` 把内容有变的便签发 `pin:data {label, body, bg, ink, lang}`（`deskSent` 记上次发的，避免重复），便签不在了发 `gone`，浮窗自己取下；浮窗打勾复用 `remind:toggle`，双击走 `pin_open_note` → `pin:edit`。同一张便签只钉一份。绳上卡片有 `spec.ref` 指向它时加 `.desk-mark` 小圆点。
- **便签附图**（`app.js` 的「note attachments」一节，Rust `attach_save` / `attach_pick` / `attach_gc`）：`note.att = [{path, w, h, thumb}]`，文件在数据目录的 `attachments/`（和剪贴板图片卡分开，清理互不影响），超过 2560 像素的长边缩小，`thumb` 是 160 像素的 PNG data URL。来源：编辑器粘贴图片（剪贴板里同时有文字时按文字粘贴）、底部「附图」选文件、编辑器打开时拖进来的图片（`files:drop` 里先截走）。每张最多 9 张（`ATT_MAX`）。图片不进 Markdown 正文。卡片 `.att-chip`、阅读视图 `.rd-att`，点开走 `pin_image`。不在各删除路径上删文件，而是 `attachGc`（启动 20 秒后、之后每 6 小时）把 `notes` + `done` + 正在编辑的 + 桌面钉图引用到的路径交给 `attach_gc`，删掉其余 10 分钟以前的文件（撤销、编辑中的不会误删）。只有图片没有文字的便签关闭编辑器时也保留。
- **钉图**（`pin.html`）：拖动改用 `startDragging()`（`data-tauri-drag-region` 双击会最大化，双击现在是缩略模式）。`view = {rot, flipH, flipV, opacity}` 存进 spec：`PW.saveSpec(patch)` 发 `pin:spec`，主窗口并进 `state.desk[].spec`，重启还原。旋转 90 / 270 时 `<img>` 宽高对调再 CSS 转，窗口按转后的宽高算。右键是原生菜单（`window.__TAURI__.menu`，权限 `core:menu:default`），不会被小窗口截掉。复制 / 另存为走 `pin_export`，按转向、翻转处理后再写剪贴板 / 存 PNG、JPEG。
- 截图：工具条「二维码」`Q` → `finish_shot` 的 `qr` 动作 → `qr_to_line(path, anchor)`（rqrr 离线识别，`decode_qr` 大图没找到时再缩一半试；`anchor` 是选区在桌面上的物理像素矩形，图片卡右键调用时不传，用光标位置）。识别到内容先发 `qr:done {texts}`，`app.js` 的 `onQrDone` 每段挂一张卡（**不复制、不放下绳子**），再 `open_qr_window` 开结果小窗 `qr.html`（标签 `qr`，同时只开一个，已开就发 `qr:data` 让页面重取）。数据放在 `QR_VIEW`，页面 `qr_get` 取；页面排好版量出自然高度后调 `qr_fit(h)`，Rust 按锚点水平居中、优先放下方、放不下放上方、都不行盖在中间，夹在那块屏的工作区里再显示（最高 3/4 屏，内容滚动）。小窗：复制全部 / 打开链接（`linkOf` 只认 http(s) 和 www.，QR 里别的协议不一键打开）/ 用它搜索（设置 `search_engine` = baidu | bing | google | custom，`search_url` 带 `{q}`；`ENGINES` 表在 `qr.html` 里，和 `settings.js` 的 `sectionSearch` 对应，自定义网址的校验在 `saveSettings`，无效时 `qr.html` 退回百度）；多码时每块各有按钮。打开链接 / 搜索后自动关；失去焦点（显示 500 ms 之后）也关，免得置顶窗口盖住刚打开的浏览器。截图界面按 `D` 用整张截图（`finish_shot` 传超大宽高，Rust 会夹回去）；托盘「截取整个桌面」走 `shot_desktop`，不开选区界面。
- **拼图**（`src/collage.html`，Rust `open_collage` / `collage_init` / `collage_pick` / `image_thumb` / `save_collage`，`app.js` 的「collage」一节）：单独的窗口（标签 `collage`，同时只开一个，不置顶）。`open_collage(paths)` 窗口已开时发 `collage:add` 追加，没开就把路径放进 `COLLAGE_INIT`，页面启动时 `collage_init` 取走。左侧图片列表来自绳子窗口：页面发 `collage:want`（启动时、窗口获得焦点时），`app.js` 回 `collage:pool`（`collagePool`，最近 60 张图片卡，文件卡里的图片没有 `thumb`，页面用 `image_thumb` 要缩略图）。整张图在页面里用 canvas 按**输出像素**排版（`gridLayout` / `longLayout`），预览是同一个 `draw` 缩小画；间距、外边距、圆角的数值以长边（长图为宽 / 高）的千分之一为单位，所以预览和导出一致。格子状态 `{k, fit: cover|contain, z, ox, oy}`，`ox/oy` 是 -1～1 的裁切位置。「原图」= 让任何一格都不缩小的长边（800～6000，长图 320～4096），长图总长超过 30000 像素时整体缩小（canvas 上限）。导出走 `save_collage(data, action)`：`line` 存卡 + 复制，`pin` 再钉到桌面，`file` 弹另存为（JPEG 先铺白底）。选项存在拼图窗口自己的 `localStorage`（`clipline.collage`）。从左侧拖到格子用指针事件自己做——Windows 上 Tauri 开着拖放时，网页里的 HTML 拖放不工作。从资源管理器拖进来走 `onDragDropEvent`。
  - 绳上多选：`picks`（卡片 id），`Ctrl`+单击**能拼的图片卡**（`imagePathOf` 有值）才切换，其它卡照旧复制；选中的卡 `.picked`，底部栏 `#collageBtn` 显示张数（✕ 取消）。有选择时 `refreshModal` 让绳子不收起；`Esc`、收起绳子都清空。日期叠展开后的小卡片不参与多选。
- 色卡：`colorForms` 借浏览器解析颜色，卡上两行（HEX / rgb，带透明度时 `#RRGGBBAA` / `rgba()`），点行复制该写法。
- 夹子手势（`attachReorder` / `attachZoneReorder` + `pullAt`）：左右拖是排序；指针比按下时往下超过 `PULL`（70px）就进入「拉下」状态（`.pulling`，卡片跟手、`data-pull` 显示提示），松手 `pinToDesk(item, isNote, true)` 在鼠标处开浮窗；拉回去又是排序。指针已捕获，拉出绳子窗口下沿也能收到事件；`set_modal` 让绳子在拖动中不收起。不能排序的卡（收藏卡、分区里只有一张）也挂上手势，只是不能左右动；文件卡不能钉（`deskSpecOf` 返回 null），夹子照旧只排序。
- **通知转待办**（`src/notice.js`，全局 `NOTICE`，也能被 node `require`）：`NOTICE.looks(text)` 判断像不像通知（有动作词，且有时间或「@全体成员 / 通知 / 请各 / 务必」之类），`NOTICE.parse(text, ref, opts)` 返回 `{title, tasks:[{text, due:{ms, hasTime, event, before}}], body, remindAt, firstDue}`。`ref` 是复制时间（卡片用 `item.ts`，编辑器粘贴用当前时间），「今天 / 本周五 / 23日」都以它为准；`opts` 来自设置 `todo_lead_min` / `todo_date_days` / `todo_date_time` / `todo_noon_off` / `todo_work_off`（`app.js` 的 `noticeOpts`）。匹配在 `norm()` 后的副本上做（全角数字、冒号一换一），位置可以直接切原文。流程：去掉微信多选复制的「名字 时间」行和 `[图片]` → `segments` 按 `①` / `1.` / `（1）` / `一、` 分条（不到两条就整段算一条）→ 每条里按句找「主句」（有动作词且有时间的第一句，否则有动作词的第一句），`COND`（注意 / 如有 / 参见…）开头的句子不单列 → `cut` 把时间去掉（只剩「上报」「缴费」这种两个字的分句整句去掉，但不会去到一个字不剩）→ `tidy` 去掉「根据…要求，」「请各单位」「谢谢」。只有日期的截止 = 当天 `todo_work_off`；提醒取最早还没过的截止，算出来已过时退一步（只有日期的改用下班前提前量，再不行取现在到截止的一半，不足 10 分钟就不设）。只认「日」前后跟着「前 / （ / 周 / 上午 / 标点」的写法，所以「7号楼」「周文馨」不会被当成日期。卡片标记 `.todo-chip` 只给 `vis === "text"`，`looksNotice` 按文字缓存；编辑器粘贴走 `onEditorPaste`，记下粘贴位置，点「转成待办」用 `edReplace` 替换（可撤销）。用户自定义词（设置 `todo_verbs` / `todo_prefixes` / `todo_times`，每行一条）随 `opts` 传入，`useOpts` 存进模块变量 `CUR`：动作词并进 `hasVerb`，称呼在 `tidy` 里去掉，时间说法由 `parseTimes` 解析成 `{word, wd, h, mi}`（设置页也用它标出看不懂的行，所以 `settings.html` 也加载了 `notice.js`），紧跟日期时当钟点用（`timeNear` 里的 `customAt`），单独出现时取下一次到点（带星期的取下一个那天）。`looksNotice` 的缓存在这些设置变了时清空。测试：`node tools/notice_test.js`（真实群通知样本 + 边界写法，有失败会返回非 0），改规则先跑它，新的真实样本也加进去。
- **浮层拉长窗口**（v1.16.0，Rust `set_tall`，`app.js` 的 `refreshModal` / `sheetOpen`）：编辑器、阅读视图、收纳袋、分类管理、文字预览、文件叠、`#ctx`（右键菜单、提醒面板、时间选择）任一打开时，绳子窗口左上角不动、高度拉到所在显示器工作区底部（任务栏不挡），`<html>` 加 `.tall`；全关掉再缩回 `notes_h`。放下绳子（`drop_line_ex`）时 `TALL` 清零，`place_window` 恢复原高度。窗口失去焦点（点任务栏、`Alt+Tab`）而浮层还开着时 `away = true` 先缩回，回到窗口再拉长——以前编辑时能点绳子下面的程序，拉长后挡住了，靠这个补回来。浮层样式都在 `styles.css` 末尾一节：从固定的上边距往下排、尺寸用 `vh`，窗口变高变矮时浮层不左右跳、只有下沿跟着动。右键菜单打开时窗口还是矮的，位置用 `ctxY` 记下想要的 y，窗口变高后 `reclampCtx` 放回去。拉长后绳子下面的透明区域点一下只关菜单，不收绳子（`pointerBelowLine`）。窗口 `resize` 只在**宽度**变了才重排绳子，高度变化不重画。
- **右键菜单与图标**（v1.19.0）：`src/icons.js`（全局 `ICONS.icon(name)`）是一套 16×16、线宽 1.25、圆头、`currentColor` 的线条 SVG，自己画的，没有引入图标库；加新菜单项先在这里补图标。菜单行一律用 `app.js` 的 `menuItem(icon, label, fn, danger)` 生成（`.mi` 样式，`danger` = 红色），菜单左边界用 `ctxX(x)`（按实际宽度夹住，要在 `ctx.hidden = false` 之后调）。文案里别再写 `✎`、`文` 这类充当图标的字符。提醒面板、分类菜单不用这套。钉图窗口的右键是系统原生菜单，没有图标。
- **另存为**（v1.19.0，`app.js` 的 `saveAs`，Rust `save_image_as` / `save_text_as`）：页面把每种格式要写的内容都备好（`kinds: [{ext, label, text}]`，第一个是默认，按 `text_drag_ext` 排），Rust 弹窗后**按用户最后定的扩展名**挑内容写；不认识的扩展名写原文 `raw`。便签的 .txt 走 `MD.text`、.html 走 `MD.page`；附图在页面里只写占位 `<img src="clipline-att:N">`，选了 html 才由 `embed_images` 读文件换成 data URL（便签文字都转义过，撞不上占位）。编码看 `text_bytes`：都是 UTF-8，txt / csv / ps1 带 BOM，文档和 Windows 脚本用 CRLF，其余 LF。弹窗期间 `dialogOpen` 让 `refreshModal` 保持 `set_modal`，绳子不收；保存后多留 1.5 秒让人看到提示。图片写盘统一走 `write_image`（钉图、拼图也用它）：JPEG 质量 92、铺白底，BMP 铺白底，其余 PNG；格式没变就直接复制原文件，目标就是卡片自己的文件时什么都不做（复制到自身会清空文件）。
- `src/md.js`：小型 Markdown 渲染器（先整体转义再生成标记，链接只给 `data-href`，由页面自己 `invoke("open_url")`）。便签卡片、阅读视图、编辑器预览、提醒卡片、更新历史共用；`MD.releases` 把 CHANGELOG 按 `## v1.2.3 · 日期` 切成各个版本；按行渲染，待办方框带 `data-idx`（源文本行号），打勾用 `MD.toggle`。待办写法兼容 `- [ ]` / `[ ]` / `[]`。提醒卡片收到整篇便签和正文起始行号 `from`（`MD.render(body, {from})`），方框的 `data-idx` 就是便签里的行号；打勾时卡片自己 `emit("remind:toggle", {id, idx, line})`，主窗口核对该行原文没变再 `toggleCheck`。提醒卡片和「已更新」卡片里各有一份同样的 Markdown 样式（`remind.html`、`news.html` 不加载 `styles.css`），改样式时几处一起改。
- 设置窗口（`settings.html` / `settings.js`）：左侧分类栏 + 右侧单页，`PAGES` 列出七页（general / invoke / clip / notes / look / about / donate；打赏页的收款码在 `src/img/donate-*.png`，是 `assets/` 里同名文件的副本），每页一个 `pageXxx(body)` 函数，`goPage` 切页后整页重绘。所有页共用一份 `draft`，「保存」一次提交；错误提示统一写在底部的 `#setErr`（`setErr()`）。打开「更新历史」时会先切到「关于」页。新增设置项时放进对应的页函数，别再加新的长区块。窗口尺寸在 `create_settings_window`（720×540，最小 600×420）。
- `src/`：前端静态页。`app.js` 主界面（绳子布局：收藏区 / 今天 / 日期叠、卡片、便签、提醒、整理），`settings.*`、`pin.html`、`shot.html`（截图选区：先选后截——拖动框选或单击选窗口，选区可拖柄调整 / 移动 / 方向键微调，回车或双击才执行；浮条是图标 + 快捷键角标，主题为 graphite 时用深色，强调色从设置读，色值表 `ACCENTS` 要和 `styles.css` 的 `data-accent` 同步；`C` 进入取色）、`annotate.html`（标注）、`remind.html`（提醒卡片）、`update.html`（更新卡片）、`news.html`（「已更新到 vX」卡片）。
  - 便签分类：分类就是「有名字的底色」，存在 `data.json` 的 `state.cats`（`[{tint, name}]`，`name` 为空时用默认名 `cat_<tint>` 翻译）；便签仍然只存 `tint`，`catOf(tint)` 查分类，不在 `cats` 里的算未分类。`TINTS` 共 12 色（含无色），所以最多 11 个分类。删除分类时把绳上和收纳袋里对应 `tint` 的便签改成 `null`。底部筛选用 `ui.cat`（`""` 全部 / tint / `"none"`），分类不到两种时不显示。
  - 收纳袋：挂在绳子右端（`updateBasket` 按 `ropeY` 定位），便签布局时右侧留出 `BAG_ROOM`。数据在 `state.done`，便签取下时复制一份加 `doneAt`（去掉提醒字段）。`cleanup` 按设置 `history_days`（默认 30，0 = 永久）清理。`#tidy` 按钮两边共用：剪贴板绳是「失效文件卡」，便签绳是「待办全部打勾的便签」（`updateNoteTidy` / `runNoteTidy`）。统计里的「项」是打勾的待办数（`MD.progress` 的第一个数）。
  - 收纳袋保留天数：收纳袋底部的「保留 N 天 ▾」由 `fillBasketKeep` 生成，点开就地选天数；改短会删掉便签时先显示「清理 N 张？」（`keepArmed`），确认后 `setHistoryDays` 先 `cleanup()`，再按 `get_settings` → 改 `history_days` → `update_settings` 写回（与「按日期」按钮同一做法）。
  - 提醒时间选择器：`showReminderPanel` 里的「自定义时间…」打开 `openTimePicker`，在同一个 `#ctx` 浮层里换成月历 + 时分（`#ctx.tp`，样式在 `styles.css` 的 `.tp-*`），不用系统的 `datetime-local`（WebView2 的弹窗没有确定按钮）。浮层里按钮的点击都要 `stopPropagation`：点击后浮层内容会重建，事件冒泡到 document 时 `closest("#ctx")` 已找不到，会被当成点在外面。Esc 由浮层自己的 `onkeydown` 处理（返回提醒面板）；全局 Esc 也改为先关 `#ctx`，再关编辑器。
  - 托盘菜单：`tray_menu(app, en)` 按 `lang` 生成，`update_settings` 里 `apply_tray_lang` 重建，所以改语言不用重启。
  - 便签卡片（`buildNoteCard`）：内容放在 `.note-clip > .note-lines`，渲染后 `measureNotes` 量高度，放不下就加 `.over`（可滚动、细滚动条）和 `.fade`（底部渐隐），`updateNoteMore` 数没完整露出来的块写进「还有 N 行」。滚动位置存在 `noteScroll`，打勾重绘后恢复，放下绳子时清空。窗口的 wheel 处理里，鼠标在 `.over` 的便签上就滚便签、不翻屏。单击便签等 250 ms 再开阅读视图（`#reader`，`openReader`），期间来了双击就取消、进编辑器。按住正文拖动（`attachNoteDragOut`，避开方框、链接、底栏、滚动条）走 `drag_text`，带 `name` = 标题纯文本作文件名，扩展名跟文字卡共用 `text_drag_ext`；夹子仍是排序。
  - 编辑器打勾：`Ctrl+Enter` 走 `tickLines`（`edLines` 改选中各行），单击落在 `[ ]` 方括号**里面**（不含两端）才切换；都经 `edReplace`，`Ctrl+Z` 可撤销。剪贴板文字卡的编辑模式（`editing._clip`）不启用。

## 踩过的坑（务必遵守）
1. **创建窗口的命令必须是 `async`**：同步命令在 Windows 上会让主线程死锁，表现为白色「未响应」窗口。
2. 绳子窗口隐藏再显示后，**wry 的拖放目标会失效**，所以每次放下绳子都会调用 `install_drop_target` 重新注册。拖到顶部接住还有兜底：松手时问资源管理器拿当前选中的文件。
3. OLE 拖出：Windows 在拖动开始时就会调用 `EnumFormatEtc` 并**缓存格式列表**，所以要列出全部格式，真正取数据时再按目标过滤；资源管理器会在松手**之后**才在后台取数据，所以要锁定最后一次判断的结果（`LAST_EXPLORER`）。
4. 截图选区页里的 `<img>` 必须禁止原生拖动（`draggable=false` + `pointer-events:none`），否则框选拖不动。
5. 前端要显示图片时，用 `read_image_data` 返回的 base64，**不要用 asset 协议**（之前出现过白屏）。
6. 自动更新靠**发布文件名**找安装文件：便携版必须含 `_portable_`、安装版必须以 `-setup.exe` 结尾（Release 工作流现在就是这样命名，改工作流时别动）。程序判断自己是哪种版本的依据是 exe 旁边有没有 `uninstall.exe`。
7. 便携版更新：运行中的 exe 可以改名但不能覆盖，所以先把自己改名为 `*.exe.old`，新文件放到原路径，再带 `--after-update <pid>` 启动新版（新版先等旧进程退出，再清理 `.old`）。安装版更新：运行 setup 带 `/P /UPDATE /R`（免打扰、保留自启动项、装完重新打开）。
8. 语言设置 `lang` 可为 `auto`：`get_settings` / `update_settings` 返回的 JSON 额外带 `sys_lang`（zh / en），前端用 `pickLang` 解析；`Settings` 默认值是 `auto`，但已存的 settings.json 保留原值。
9. 提醒卡片 / 更新卡片自带中英文表：提醒卡片的语言由主窗口随数据传过来（`lang`），缺省时自己读设置；更新卡片读 `get_settings`。更新出错的文字来自 Rust（中文），`update.html` 的 `ERR_EN` 按前缀翻译——在 `update.rs` 新增或修改错误文字时，记得同步这张表。
10. **截图界面调用的命令一律 `async`**：同步命令跑在主线程上，等 `SHOT` 锁（背景 JPEG 编码时被占着）会把全屏置顶的截图窗口冻住，表现为鼠标能动、什么都点不了。拿 `SHOT` 用 `shot_lock()`（锁中毒也能取回），拷出数据就放锁，别在锁里做慢活。截图页的诊断写进 `clipline-debug.log`（`shot_log`，带窗口标签）。
11. **截图界面用软件绘制**（`--disable-gpu`，单独的 WebView2 数据目录 `EBWebView-shot`——浏览器参数不同的窗口必须用不同的数据目录，还要自己带上 wry 默认的 `--disable-features=…`）：显卡绘制时，框选后整个桌面连指针一起卡住，只有键盘能用（v1.10.0～v1.10.2，迷你主机核显 + 双屏上复现，加 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--disable-gpu` 启动就好了）。别改回去。截图界面每块屏一个窗口；遮罩用四块面板而不是 `box-shadow: 0 0 0 9999px`；`pointermove` 按 `requestAnimationFrame` 合并。
12. 版本比较只看 `主.次.修订` 三段数字；发布时 `tauri.conf.json`、`Cargo.toml` 的版本号和标签必须一致，否则会反复提示更新。
13. `pinnote.html` 拖动窗口用 `startDragging()`，**不用 `data-tauri-drag-region`**：后者双击会最大化窗口，而双击便签浮窗是「打开编辑器」。
14. `update_settings` 不接收前端传来的 `skipped_version` / `seen_version`（防止早开的设置窗口拿旧值覆盖）；设置里「恢复提醒」要走单独的 `clear_skipped_update`。

## 在 Linux 上检查 Windows 代码
```bash
# 一次性：把 rust 标准库源码放进 sysroot（rustup 下载不了时，从 GitHub 拉对应版本的 library/）
RUSTC_BOOTSTRAP=1 cargo check -Zbuild-std=std,panic_abort --target x86_64-pc-windows-msvc
```
拉源码的做法：`git clone --depth 1 --branch <rustc 版本号> --filter=blob:none --sparse https://github.com/rust-lang/rust.git`，`git sparse-checkout set library`；`library/backtrace` 是子模块，要按 `git ls-tree HEAD library/backtrace` 给出的提交号从 `rust-lang/backtrace-rs` 单独拉下来放进去；最后把 `library` 链接到 `$(rustc --print sysroot)/lib/rustlib/src/rust/library`。

## 发布
- 改 `src-tauri/tauri.conf.json` 和 `Cargo.toml` 的版本号（`Cargo.lock` 里 clipline 的版本跟着变），更新 `RELEASE_NOTES.md`，并在 `CHANGELOG.md` 和 `CHANGELOG.en.md` 最上面各加一节 `## vX.Y.Z · 日期`——「已更新」卡片按版本号找这一节，找不到就显示「没有写更新说明」。
- 工作流里的 Actions 都已是 Node.js 24 版本（checkout@v7、setup-node@v7、upload-artifact@v7、action-gh-release@v3、rust-cache@v2.9+）。
- 运行 Actions → **Release** 工作流：默认直接发布（`publish=true`）；想先试再发，取消勾选 `publish` 即生成草稿。推送 `v*` 标签也会直接发布。标签会自动打在当前提交上。
- 注意：在 Claude 会话里无法编辑或发布已有的 Release（GitHub 接口拒绝），草稿只能由仓库主人在网页上点「Publish release」。
- 只改发布说明不用重新编译：运行 **Release notes** 工作流，填上标签即可。
- 排查问题：在 exe 旁边放一个空的 `clipline-debug.log`，程序就会写诊断日志。
- 截图：`使用说明.md` 用的配图在 `assets/guide-*.png`，界面改了要记得重截；README 首图是 `assets/screenshot.png`。
- 图标：全部由 `tools/make_icons.py` 从一份 SVG 模板生成（需要 `rsvg-convert` 和 Pillow）：`assets/icon.svg`、`src-tauri/icons/` 下的 png / ico、五种托盘图标（`src-tauri/icons/tray/` 和设置页预览用的 `src/img/tray-*.png`）。托盘图标和 ico 里 32 像素及以下的帧用简化画法 `svg_small`（16 像素下取景框和细线会糊成一片），48 像素起用完整画法。改图标只改脚本里的模板或颜色表，再运行一次。
- 外观页的托盘图标按强调色的顺序排（陶土橙、薄荷绿、晴空蓝、深海蓝、徕卡红），设置里存的 id（a–e）不变。

## 设计决定
已经定下的取舍，改之前先想清楚当初为什么这样定。

- **剪贴板绳上的文字卡不渲染 Markdown**：复制来的东西要原样显示、原样复制，`**` `#` 之类的符号本来就是内容的一部分。只有便签（自己写的）和提醒卡片按 Markdown 显示。
- **链接备注限 100 字**：备注是认出这个链接用的一句话，卡片上最多显示两行；更长的内容请写便签。
- **便签不做悬浮放大**：绳子窗口高度是固定的，放大的卡片会被截掉，还会挡住相邻卡片，也和按住夹子拖动排序冲突。看全文用单击打开的阅读视图。
- **显示不全时用渐隐 +「还有 N 行」+ 滚轮滚动**，不改卡片大小：卡片整齐划一，绳子的排布不受内容长短影响。滚轮只在鼠标停在放不下的便签上时滚便签，滚到底也不翻屏（免得一不小心跳页）；其他地方照旧翻屏。
- **「还有 N 行」按显示出来的块计数**：一段自动折行的长文字算一行，代码块按它自己的行数算。数的是读者看到的「行」，不去算折行。
- **单击便签 = 阅读视图，双击 = 编辑**：阅读视图能打勾、点链接，但不能改文字，免得看的时候误改。单击要等约 250 ms 确认不是双击，这点延迟是有意的。
- **阅读视图是绳子窗口里的浮层，不是独立窗口**：不碰 Rust、不抢焦点，打勾直接改主窗口里的数据；代价是高度受绳子窗口限制（约 360px），长便签在里面滚动。
- **便签分类 = 有名字的颜色，一张便签只属于一个分类**：不做多标签。多标签要做标签管理和组合筛选，对挂在绳上的便签太重；单分类像记账软件，选起来最省事，而且老便签按颜色自然归类，不用迁移。
- **便签取下 = 完成，进收纳袋**：「取下」默认留记录，方便按月统计；真的不想留的走右键「删除（不进收纳袋）」。收纳袋只做计数，不做图表，免得变成另一个待办软件。
- **顶边加「滑行」触发，不改成只能滑行**（v1.18.0）：停留触发的误呼出来自「往上甩到标签栏、停住、点」，横着贴顶边走一大段几乎只会是有意的。按净距离算不按累计路程，免得在标签栏上来回晃凑够距离。默认仍是停留，老用户不变。按应用排除（「浏览器里不触发 / 改用滑行」）评估后暂缓：有了滑行基本用不上，真要做倾向于「这些应用里改用滑行」，别挡死呼出。提示用顶边细线，不改系统指针（`SetSystemCursor` 崩溃后改不回来）、不做跟随鼠标的拖尾（开销大）。
- **截图先选后截**：拖动、单击窗口都只是「选」，回车 / 双击 / ✓ 才「拍」。同一个手势在成为图片之前还能改，不必拍完再重来。
- **截图暂不支持跨屏框选**（v1.11.0 评估后搁置）：要把选区坐标改成以整个桌面为准，跨窗口拖动时换算不同缩放，拖柄、工具条也要跨屏，等于重写刚稳定下来的截图界面。真要做，先考虑便宜的「一键截整个桌面」。
- **浮层不拆成独立窗口，改为临时拉长绳子窗口**（v1.16.0）：编辑器、阅读视图、收纳袋和主窗口的数据（保存、附图、提醒、撤销、粘贴转待办）绑得很紧，拆成窗口要改成跨窗口传消息；拉长窗口代码全留在原页面，只是可用高度变成整屏。代价是拉长时挡住下面的程序，所以切到别的应用时先缩回去。
- **顶边触发范围默认避开两角**（v1.16.0）：浏览器最大化时关闭按钮、标签栏贴着顶边，整条都触发时关窗口常误呼出。只限制悬停和拖文件接住，快捷键、托盘不受影响。
- **拼图做成单独的窗口，在页面里用 canvas 合成**（v1.15.0）：不碰截图选区界面；Rust 只收最后一张 PNG，和「标注」同一套存卡做法。多选用 `Ctrl`+单击——原来 `Ctrl`+单击和单击一样是复制，没占用；排序（夹子）、拖出（正文）、钉住（往下拉）的手势都不用动。「拼长图」是把已有的图接起来，和下面不做的「滚动截长图」不是一回事。
- **二维码结果用独立小窗，不放在绳子浮层里**（v1.17.0）：截图后绳子不在眼前，小窗挂在选区旁边最顺手；结果照旧挂上绳留底，但不自动复制，复制交给「复制全部」。「打开链接」只开 http(s)，二维码里可能是任意协议（`ms-settings:`、`file:` 等），一张图不该一键打开它们。
- **只允许运行一个实例**（v1.17.0）：两个进程会各自监听剪贴板、互相覆盖 `data.json`、抢快捷键。再次启动 = 呼出已在运行的那个。
- **截图不做翻译、长图**：Windows 没有系统自带的离线翻译，要做就得接在线服务（Key、联网、隐私），和本程序轻量离线的定位冲突；长图要模拟滚动再拼接，各应用表现差异大。以后要做也是可选功能。
- **通知转待办按规则识别，不接大模型**：离线、不联网、不要 Key，和「看不见的内容不出本机」一致；规则认不全，所以一律先打开编辑器让人确认，不自动生成便签（群里复制的东西多，自动生成会把便签绳堆满）。
- **附图不写进正文**（v1.14.0）：图片放在 `note.att`，不插 `![]()`。卡片高度、「还有 N 行」、拖出存 .md、钉到桌面、提醒卡片、复制内容都不用改，也不会出现拖出去的 .md 里图片路径失效。代价是图片不能夹在文字中间。
- **便签另存的 .txt 去符号，拖出的 .txt 保留原文**（v1.19.0）：另存为时 .md 和 .txt 并排摆着，内容一样就没有选的意义，所以 .txt 是给人看的版本；拖出只有一种格式（设置里定），保留原文不丢信息。
- **另存为提供 HTML，不提供 Word**（v1.19.0）：带附图、带排版的版本用一个自包含网页就够，Word 也能打开；真要 .docx 得引入 zip 库再手写文档结构，先看有没有人需要。文件卡不加「另存为」：它指的就是原文件，拖出或复制即可。
- **不做键盘快速粘贴**（v1.14.0 评估后不做）：晾衣绳是「碰顶边、扫一眼、点卡片」的鼠标用法，再加一套键盘选卡只会多记按法。
- **不记录的应用不只看标题**：聊天软件、浏览器、编辑器的窗口标题会随会话 / 标签页 / 文件变，只比标题，用户加进去的词一会儿就失效（SnowAir 踩过同样的坑）。
- **不做便签录音**：麦克风权限、音频存储、波形与续录的成本高，离剪贴板 + 便签的核心用途远。
- **更新历史打包进程序、只维护一份**：`CHANGELOG.md` / `CHANGELOG.en.md` 编译时嵌入，不联网也能看，也不必再维护一份网页或 JSON。
- **「已更新」卡片每个版本只弹一次，新装和降级不弹**：新用户还没用过旧版，没有「更新了什么」可言；降级多半是在排查问题，不打扰。
- **设置用分类栏而不是一长页**：设置项越来越多，一长页要一路往下拖；分类栏每页一屏，和 Windows 自己的设置一致。
- **提醒时间用月历 + 数字，不用表盘**：表盘要分两步拨（先时后分），鼠标操作比滚轮或直接输入慢，而且绳子窗口只有约 360px 高，放不下够大的表盘。
- **便签「复制内容」复制 Markdown 原文**：粘回便签还是原样；要纯文本的话打开阅读视图选中复制。
- **钉到桌面 = 多一个视图，原卡留在绳上**：钉住不是搬走，绳上的卡照常复制、排序、清理；文字卡钉出去存快照，免得剪贴板清理把桌面上的浮窗带走；便签钉出去是同步的，因为便签本来就会改。
- **钉住的窗口默认置顶，可在窗口上关掉**：不做「贴在桌面层」（像 Windows 便笺那样在所有窗口下面）——Win+D、虚拟桌面切换时在桌面层的窗口表现不稳定。
- **拉下夹子钉住，不用另一种拖法**：按住正文拖已经是「拖出到别的程序 / 存成文件」，夹子原来只做左右排序，往下拉正好空着，也最像把卡片从绳上摘下来。
- **更新卡片里的说明来自 GitHub 发布页，「已更新」卡片的说明来自程序自带的 CHANGELOG**：前者是还没装上的新版本，只能联网取；后者是已经装上的版本，用自带的。
