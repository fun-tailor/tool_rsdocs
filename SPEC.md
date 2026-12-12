# rsdocs 规格说明

本文件是项目的持久化上下文。后续修改代码、补测试或换会话时，先读这份文件。

## 1. 目标

用 Rust 写一个 CLI，把 Rust 文档整理成可离线阅读、可被阅读软件扫描的“文档库”：

1. **std 文档**：从本机 rustup 工具链的 `share/doc/rust/html` 中抽取 `std` 及所需 auxiliary 文件，打成一个自包含目录/zip。
2. **单 crate 文档**：对单个库运行 `cargo doc --no-deps`，把 `target/doc` 整理成自包含目录/zip。
3. **shell index**：在每个结果库第一层生成一个极简 `index.html`，跳转到真正的文档入口；这个生成器同时做成独立工具，其他项目也能用。

## 2. 已确定的产品决策

| 项目 | 决定 |
|---|---|
| 代码结构 | **单个 Cargo crate，两个 bin**：`rsdocs`（主 CLI）、`shell_index`（独立工具） |
| 包名 | `rsdocs` |
| std 命名 | 单工具链：`rust-<version>`；多工具链：`rust-<version>-<toolchain>` |
| std 版本 | 优先读 `version_info.html`，失败再跑工具链的 `rustc --version` |
| std 默认内容 | 只带 `std/` + 必需 auxiliary |
| std 可选内容 | `--with-deps`：带 `crates*.js` 中列出的其它 crate；`--with-src`：带 `src/` 和 `src-files*.js` |
| crate 命名 | `<package>-<version>` |
| crate 内容 | 默认 `cargo doc --no-deps`，复制整个 `target/doc`；默认带 `src/`，可 `--no-src` |
| `trait.impl/` / `type.impl/` | 存在就复制，不存在就跳过（rustdoc 按需生成） |
| 默认输出位置 | **当前目录** |
| 默认格式 | **zip**，zip 内含顶层 `<package>/`；`--no-zip` 输出文件夹 |
| zip 压缩 | deflate；小文件若压缩后更大则 stored |
| UTF-8 标志 | 默认所有 zip 条目设置 general purpose bit 11；`--no-utf8-flag` 可关 |
| shell 位置 | 结果库第一层，和 `std/` 或 `clap/` 同层 |
| shell 命名 | 结果根没有 `index.html` → `index.html`；已有 → 不覆盖，写 `(shell)index.html` 并 warning |
| std 官方 landing | `html/index.html` **不复制**；因此 std 包根没有原 index，shell 用 `index.html` |
| 源目录 | **永远只读**；只在 staging 中写 shell，最后原子移动 |
| 默认语言 | CLI 提示中文，命令/选项英文 |

## 3. 结果布局

### 3.1 std

```
rust-1.100.0/
├── index.html                 # shell -> ./std/index.html
├── std/                       # rustdoc std 文档
├── static.files/
├── trait.impl/                # 存在才复制
├── type.impl/                 # 存在才复制
├── search.index/
├── help.html
├── settings.html
└── crates1.100.0.js           # 文件名随版本变化
```

带 `--with-src` 时额外：

```
├── src/
└── src-files1.100.0.js
```

带 `--with-deps` 时额外复制 `crates*.js` 里 `ALL_CRATES` 列出的其它 crate 目录（通常为 `alloc/`、`core/`、`proc_macro/`、`std_detect/`、`test/`；`std/` 已复制）。

### 3.2 单 crate

```
clap-4.5.0/
├── index.html                 # shell -> ./clap/index.html
├── clap/
│   └── index.html             # rustdoc 原始入口，不动
├── search.index/
├── src/
├── static.files/
├── trait.impl/                # 有才复制
├── type.impl/                 # 有才复制
├── crates.js
├── help.html
├── settings.html
├── src-files.js
└── .lock                      # 保留，无害
```

说明：

- `cargo doc` 的输出根通常**没有** `index.html`，所以 shell 默认叫 `index.html`。
- 如果 `target/doc` 根已有 `index.html`（例如用户手工放置），复制后在 staging 根检测到冲突，shell 写成 `(shell)index.html` 并 warning。
- 包名 `my-crate` 的文档目录通常是 `my_crate`（lib target 名），shell 目标用文档目录名，不用包名。

## 4. shell index

参考文件：项目根目录的 `index.html`。

生成内容：

```html
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta http-equiv="refresh" content="0; url=./clap/index.html">
  <title>clap docs</title>
  <script>location.replace("./clap/index.html");</script>
</head>
<body>
  <p>Redirecting to <a href="./clap/index.html">clap docs</a>…</p>
</body>
</html>
```

规则：

- `<title>` 可配置，默认 std 为 `Rust <version> std docs`，crate 为 `<package> docs`。
- 目标路径统一用 `/`；相对路径自动补 `./` 和 `/index.html`。
- 目标、标题、正文都做 HTML 转义；JS 字符串额外转义 `<`、`>`、`&`、引号、换行。
- 不修改任何原始 `index.html`。
- 若结果根已有 `index.html`：
  - 不覆盖；
  - 写 `(shell)index.html`；
  - stderr 打印 warning，提示用户如要让阅读软件扫描到 shell，需要自行处理原 index。

### 4.1 独立工具 `shell_index`

```text
shell_index <TARGET>
  <TARGET>            # 子目录名 clap，或相对路径 ./clap/index.html
  --root <DIR>        # 文档根目录，默认当前目录
  --title <TEXT>      # 默认从目标 index 的 <title> 推导，否则 "<dir> docs"
  --output <FILE>     # 默认 <root>/index.html（冲突时回退 (shell)index.html）
  --text <TEXT>       # 正文链接文字，默认同 title
  --lang <LANG>       # 默认 en
  --force             # 显式覆盖 --output 指定的文件
```

不依赖 rustup/cargo，可用于任意静态文档目录。

## 5. CLI `rsdocs`

### 5.1 `rsdocs std`

```text
rsdocs std
  --toolchain <NAME>        # 不指定且多个有文档的工具链时交互选择
  --rustup-home <DIR>       # 默认 $RUSTUP_HOME，再退到 ~/.rustup
  --html-dir <DIR>          # 直接指定 .../share/doc/rust/html，跳过工具链发现
  --version <V>             # --html-dir 时无法解析版本可手动指定
  --suffix <auto|always|never>  # 默认 auto：有多个提供文档的工具链时加工具链后缀
  --out <DIR>               # 默认当前目录
  --no-zip
  --no-utf8-flag            # 关闭 zip 条目的 UTF-8 文件名标志
  --with-src
  --with-deps
  --title <TEXT>
  --force
  --keep                   # zip 模式保留未压缩目录
  --dry-run                # 只打印计划，不复制
```

流程：

1. 解析 rustup home。
2. 扫描 `toolchains/*`，检查 `share/doc/rust/html/std/index.html` 是否存在。
3. 读 `settings.toml` 的 `default_toolchain` 作为默认项。
4. 版本：`version_info.html` → `rustc --version` → `--version`。
5. 选择工具链（`--toolchain` / 唯一 / 交互）。
6. 计算包名，应用 suffix 规则。
7. staging 复制：
   - 必需：`std/`、`static.files/`、`search.index/`、`crates*.js`
   - 可选：`trait.impl/`、`type.impl/`、`help.html`、`settings.html`
   - `--with-src`：`src/`、`src-files*.js`
   - `--with-deps`：`crates*.js` 里的其它 crate 目录
8. 写 shell `index.html` → `./std/index.html`。
9. 发布（zip 默认 / 文件夹）。

### 5.2 `rsdocs crate`

```text
rsdocs crate
  -p, --package <NAME>
  --manifest-path <PATH>
  --doc-dir <DIR>           # 已有 target/doc，不跑 cargo doc
  --name <NAME>             # --doc-dir 时手动指定包名
  --version <V>             # --doc-dir 时手动指定版本
  --doc-crate <NAME>        # --doc-dir 时手动指定 rustdoc 目录名
  --deps                    # 默认 --no-deps
  --temp-dir <DIR>          # 无项目/找不到 crate 时，临时项目的父目录（必须纯 ASCII）
  --crate-version <REQ>     # 临时项目依赖版本要求，默认 *
  --crate-path <DIR>        # 临时项目使用本地 path 依赖（本地 crate 测试）
  --keep-temp               # 保留生成的临时项目
  --out <DIR>               # 默认当前目录
  --no-zip
  --no-utf8-flag            # 关闭 zip 条目的 UTF-8 文件名标志
  --no-src                  # 默认带 src/
  --title <TEXT>
  --force
  --keep
  --dry-run
```

流程：

1. 默认 `cargo metadata --no-deps` 取工作区包名、版本、target 名、target 目录。
2. 如果 `-p <name>` 命中工作区成员：运行 `cargo doc -p <name> --no-deps`。
3. 如果 `-p <name>` 不在工作区，但出现在完整依赖图（`cargo metadata` 不带 `--no-deps`）中：
   - 视为“依赖 crate”；
   - 在当前项目运行 `cargo doc -p <name> --no-deps`；
   - 只打包目标 crate 的文档目录（跳过 `target/doc` 里其它 crate 的陈旧输出）。
4. 如果不在 Cargo 项目里，或 crate 既不是成员也不是依赖：
   - 必须提供 `-p <name>`；
   - 创建临时项目：`--temp-dir <父目录>` 指定位置；未指定时交互询问；留空用 `%TEMP%`；
   - 临时路径必须**纯 ASCII**（中文/非 ASCII 路径会导致 Cargo 出问题），否则报错；
   - 临时项目依赖默认 `name = "*"`，可用 `--crate-version` 指定版本要求，或 `--crate-path` 使用本地 path 依赖；
   - 运行 `cargo doc -p <name> --no-deps`，打包后删除临时项目；
   - `--keep-temp` 保留临时项目并打印路径。
5. 确定文档目录：`<target_directory>/doc/<doc_crate_name>`。
6. 复制文档到 staging（工作区成员：复制整个 `target/doc`；依赖/临时项目：只复制目标 crate 目录 + 共享资源）。
7. `--no-src` 时跳过 `src/` 和 `src-files*.js`。
8. 写 shell `index.html` → `./<doc_crate_name>/index.html`。
9. 发布。

`--doc-dir` 模式：

- 只有显式给了 `--package` 或 `--manifest-path` 时才使用 `cargo metadata`（避免当前目录属于无关项目时取错包名）。
- 否则从 doc 目录自动找唯一的 crate 目录；多个则报错，要求 `--doc-crate`。
- 包名默认等于 doc crate 名，版本默认 `unknown`，并 warning。

### 5.3 `rsdocs list`

列出工具链：名称、版本、是否默认、是否有 rust-docs。

## 6. 工具链发现

- `--rustup-home` > `RUSTUP_HOME` > `~/.rustup`（Windows 用 `USERPROFILE`）。
- 工具链目录：`<rustup-home>/toolchains/<name>`。
- 文档目录：`<toolchain>/share/doc/rust/html`。
- 有文档判定：`html/std/index.html` 存在。
- 默认工具链：`<rustup-home>/settings.toml` 的 `default_toolchain`。
- 版本解析：
  - `html/version_info.html` 中 `Rust</a> 1.100.0`；
  - 回退 `<toolchain>/bin/rustc[.exe] --version`。
- 选择：
  - `--toolchain` 精确匹配；
  - 只有一个有文档 → 自动；
  - 多个 + stdin 是终端 → 数字/名称交互；
  - 多个 + 非交互 → 报错列出候选。
- 指定了没有 rust-docs 的工具链 → 报错并提示：
  `rustup component add rust-docs --toolchain <name>`。

## 7. zip

- 自写最小 ZIP32 writer，不依赖 `zip` crate。
- 所有条目 general purpose flags = `0x0800`（UTF-8 name flag）；默认开启，`--no-utf8-flag` 时置 0。
- 固定 DOS 时间 1980-01-01。
- deflate（`flate2`），压缩后不小于原文则 stored。
- 条目名统一 `/`，顶层 `<package>/`。
- 限制：条目数 ≤ 65535，单文件/archive ≤ 4 GiB；超出报错。
- CRC32 用 `crc32fast`。

## 8. 模块与文件

```text
rs_docs\
├── Cargo.toml
├── SPEC.md                      # 本文件
├── html目录说明.md              # rustup html 目录说明
├── README.md                    # 快速使用
├── index.html                   # 参考模板（保留）
├── src\
│   ├── lib.rs
│   ├── naming.rs                # 包名、文件名、版本解析
│   ├── shell_index.rs           # shell HTML
│   ├── toolchain.rs             # rustup 发现/选择
│   ├── staging.rs               # 复制、原子发布
│   ├── zip.rs                   # ZIP32 writer
│   ├── cargo_doc.rs             # cargo metadata / cargo doc
│   └── bin\
│       ├── rsdocs.rs            # 主 CLI（待写）
│       └── shell_index.rs       # 独立工具（待写）
└── tests\
    ├── shell_index.rs           # 待写
    ├── zip_flag.rs              # 待写
    ├── std_pack.rs              # 待写
    └── crate_pack.rs            # 待写
```

当前状态：

- [x] `Cargo.toml`
- [x] `src/lib.rs`
- [x] `src/naming.rs`
- [x] `src/shell_index.rs`
- [x] `src/toolchain.rs`
- [x] `src/staging.rs`
- [x] `src/zip.rs`
- [x] `src/cargo_doc.rs`
- [x] `SPEC.md`
- [x] `html目录说明.md`
- [x] `README.md`
- [x] `src/bin/rsdocs.rs`
- [x] `src/bin/shell_index.rs`
- [x] 编译通过
- [x] 单元测试
- [x] 集成测试
- [x] 本机 std 真实打包 smoke test

## 9. 测试计划

1. **单元测试**
   - `naming`：非法字符、Windows 保留名、版本解析、标题去后缀。
   - `shell_index`：目标归一化、HTML/JS 转义、`index.html` 冲突回退、标题推导。
   - `toolchain`：`settings.toml` 解析、伪工具链发现、缺 rust-docs 报错。
   - `staging`：过滤复制、zip + keep、拒绝覆盖。
   - `zip`：UTF-8 标志、中央目录、解压回读（含中文名）。
2. **集成测试**
   - `tests/std_pack.rs`：伪 `RUSTUP_HOME` + 两个工具链；验证选择、命名后缀、复制清单、原文件不变、`--with-src`、`--with-deps`、`--no-zip`。
   - `tests/crate_pack.rs`：伪 `target/doc`；验证整目录复制、`trait.impl`/`type.impl` 有则复制、`src/` 默认带/`--no-src`、已有根 `index.html` 时生成 `(shell)index.html` 并 warning。
   - `tests/shell_index.rs`：独立工具对 `--root/--title/--output` 的行为。
3. **手动 smoke test**
   - 本机 `RUSTUP_HOME=I:\RUST\.rustup`，工具链 `stable-x86_64-pc-windows-msvc`，Rust 1.100.0。
   - 跑 `rsdocs std --toolchain stable-x86_64-pc-windows-msvc --no-zip --keep`，打开结果 `index.html`，验证 std 页面、搜索、样式。
   - 用临时 crate 验证 `rsdocs crate`。

## 10. 已知坑

1. rustup std 文档的文件名带版本后缀：
   - `crates1.100.0.js`
   - `src-files1.100.0.js`
   - `search.index/root1.100.0.js`
   cargo doc 输出不带后缀：
   - `crates.js`
   - `src-files.js`
   - `search.index/root.js`
   **必须用 glob，不能硬编码。**
2. `crates*.js` 和 `search.index` 包含所有 crate。只复制 `std/` 时，搜索到 `core::…` 等会 404；`--with-deps` 可解决，但 `core/` 约 252 MB。
3. `type.impl/` 约 25.6 MB，`trait.impl/` 约 1.7 MB；直接整目录复制。
4. std `src/` 约 86 MB；默认不带，`--with-src` 可带。
5. `trait.impl/`、`type.impl/` 不是每次生成；没有 impl 的 crate 不会有。
6. `cargo doc` 的 crate 目录名是 target 名（连字符变下划线），不是包名。
7. 源目录永远只读；shell 只在 staging 写。
8. Windows 保留名/长路径/`(shell)index.html` 的括号都要注意。
9. zip 的 UTF-8 标志必须自己写；常见 zip 库只对非 ASCII 名置位。
10. 某些阅读软件不跟随 meta refresh；保留 JS 和 `<a>` 兜底。
11. `-p <name>` 默认只在工作区成员里找；依赖 crate 需要完整 `cargo metadata`，本项目已自动回退。
12. 临时项目路径必须纯 ASCII：中文用户名/目录会让 cargo 或链接器出错，所以交互输入会校验，默认 `%TEMP%` 也会校验。
13. 依赖 crate 的 `target/doc` 可能残留之前构建的其它 crate 目录，打包时只复制目标 crate 的目录。

## 11. 本机实测数据（2026-12，Rust 1.100.0）

`RUSTUP_HOME=I:\RUST\.rustup`

| 目录 | 文件数 | 大小 |
|---|---:|---:|
| `std/` | 2 556 | 118.9 MB |
| `static.files/` | 34 | 1.8 MB |
| `trait.impl/` | 219 | 1.7 MB |
| `type.impl/` | 69 | 25.6 MB |
| `search.index/` | 2 350 | 9.6 MB |
| `src/` | 833 | 85.8 MB |
| `core/` | 54 718 | 252.2 MB |
| `alloc/` | 378 | 30.8 MB |
| `proc_macro/` | 38 | 0.9 MB |
| `test/` | 80 | 1.0 MB |
| `std_detect/` | 25 | 0.1 MB |

默认 std 包约 **150 MB**（未压缩）；`--with-deps` 会显著增大（`core/` 是大头）。
