# rsdocs

打包文档 小工具，rust std 或 单个crate 

### 典型用法

```
rsdocs crate -p clap #输出 crate clap 的文档
rsdocs std           #输出 std (rust api 文档)

#常用选项
--out <DIR>        输出目录（默认当前目录）
--no-zip           输出文件夹而不是 zip
```
生成的文档文件夹，第一层带一个 `index.html`（若没有的话），可供本人另一个项目使用:  [offlinedocs_viewer](https://github.com/fun-tailor/offlinedocs_viewer)

---

把 Rust 文档整理成可离线阅读、可被阅读软件扫描的文档库。<br>
两个 CLI exe (其中`rsdocs`为主，`shell_index`是辅助工具)

- `rsdocs`：主 CLI，负责 std 文档和单 crate 文档。
- `shell_index`：独立工具，只生成第一层跳转 `index.html`，不依赖 Rust 文档。

详细设计见 [SPEC.md](SPEC.md)；rustup html 目录说明见 [html目录说明.md](html目录说明.md)。

## 构建

```powershell
cargo build --release
```

生成：

```
target\release\rsdocs.exe
target\release\shell_index.exe
```

安装到 Cargo bin：

```powershell
cargo install --path . --bin rsdocs --bin shell_index
```

## 用法

### 打包 std 文档

```powershell
# 自动发现 RUSTUP_HOME，只有一个带 rust-docs 的工具链时直接使用
rsdocs std

# 指定工具链，输出未压缩目录
rsdocs std --toolchain stable-x86_64-pc-windows-msvc --no-zip

# 带源码页和跨 crate 文档（core/alloc/...）
rsdocs std --with-src --with-deps

# 指定输出目录
rsdocs std --out .\docs
```

结果（默认 zip）：

```
.\rust-1.100.0.zip
```

解压后：

```
rust-1.100.0\
├── index.html          # shell -> ./std/index.html
├── std\
├── static.files\
├── trait.impl\
├── type.impl\
├── search.index\
├── help.html
├── settings.html
└── crates1.100.0.js
```

### 打包单个 crate

```powershell
# 工作区成员
rsdocs crate -p clap
rsdocs crate --manifest-path .\Cargo.toml -p clap --no-zip

# 当前项目的依赖 crate（不在工作区也可以）
rsdocs crate -p anyhow

# 不在 Cargo 项目里：生成临时项目来抓取 crate（例如 anyhow）
# 临时路径必须纯 ASCII；留空则使用 %TEMP%
rsdocs crate -p anyhow
rsdocs crate -p anyhow --temp-dir C:\temp\rsdocs-build

# 本地 crate（用 path 依赖，适合离线/测试）
rsdocs crate -p my-lib --crate-path ..\my-lib

# 已有 target/doc
rsdocs crate --doc-dir .\target\doc --name clap --version 4.5.0 --doc-crate clap
```

依赖 crate 或临时项目只打包目标 crate 的目录；工作区成员仍复制整个 `target/doc`。

结果：

```
clap-4.5.0\
├── index.html          # shell -> ./clap/index.html
├── clap\
│   └── index.html      # rustdoc 原始入口
├── search.index\
├── src\
├── static.files\
├── trait.impl\         # 有才复制
├── type.impl\          # 有才复制
├── crates.js
├── help.html
├── settings.html
├── src-files.js
└── .lock
```

### 只生成 shell index

```powershell
# 在 target\doc 根生成 index.html，指向 ./clap/index.html
shell_index clap --root .\target\doc --title "clap docs"

# 其他项目的静态文档也能用
shell_index .\api\index.html --root .\public --title "API docs"
```

规则：

- 结果根没有 `index.html` → 写 `index.html`。
- 已有 `index.html` → 不覆盖，写 `(shell)index.html` 并 warning。

### 查看工具链

```powershell
rsdocs list
```

## 默认行为

| 项目 | 默认 |
|---|---|
| 输出位置 | 当前目录 |
| 格式 | zip（含顶层 `<包名>/`） |
| std 内容 | 只 `std/` + 必需 auxiliary |
| std `src/` | 不带 |
| crate `src/` | 带 |
| `trait.impl` / `type.impl` | 存在才复制 |
| zip UTF-8 标志 | 所有条目设置 bit 11 |
| 多工具链 | 交互选择；非交互需 `--toolchain` |

## 常用选项

```text
--out <DIR>        输出目录（默认当前目录）
--no-zip           输出文件夹而不是 zip
--no-utf8-flag     关闭 zip 条目的 UTF-8 文件名标志
--force            覆盖已有输出
--keep             zip 模式保留未压缩目录
--dry-run          只打印计划
--with-src         std 带 src/
--with-deps        std 带 core/alloc/... 
--no-src           crate 不带 src/
--temp-dir <DIR>   无项目时临时项目父目录（必须纯 ASCII）
--crate-version V  临时项目依赖版本要求（默认 *）
--crate-path DIR   临时项目使用本地 path 依赖
--keep-temp        保留临时项目
```

## 说明

- `-p <name>` 的查找顺序：工作区成员 → 当前项目的依赖 crate → 临时项目（从 crates.io 获取或 `--crate-path`）。
- 临时项目默认创建在 `%TEMP%`，打包完成后删除；`--keep-temp` 保留。
- 临时路径必须纯 ASCII：带中文的路径会让 Cargo 失败，工具会直接报错。
- 源文档目录永远只读；所有修改只发生在临时 staging 里，最后原子移动。
- std 文档里的 `crates*.js`、`src-files*.js`、`search.index/root*.js` 带版本后缀；cargo doc 输出不带。工具用 glob 匹配。
- 只带 `std/` 时，搜索到 `core`/`alloc` 的条目会 404；需要完整链接用 `--with-deps`（`core` 体积很大）。
- `trait.impl/`、`type.impl/` 是 rustdoc 按需生成的，没有 impl 的 crate 不会生成。
