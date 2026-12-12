# rustup `share/doc/rust/html` 目录说明

本文件说明 rustup 工具链里 `share/doc/rust/html/` 下各文件夹和文件的用途，以及 `rsdocs` 默认复制什么、可选复制什么、为什么。

本机示例：

```
RUSTUP_HOME=I:\RUST\.rustup
工具链=stable-x86_64-pc-windows-msvc
Rust=1.100.0
文档根=I:\RUST\.rustup\toolchains\stable-x86_64-pc-windows-msvc\share\doc\rust\html
```

## 1. 总体结构

`html/` 是 rustdoc 生成的整套 Rust 文档站点，包含：

- 标准库各 crate 的 API 文档；
- Rust 书籍、指南、参考手册；
- 所有页面共用的 CSS/JS/字体/图标；
- 搜索索引；
- trait/type 实现索引；
- 源码 HTML；
- 一些根页面和版本信息。

`rsdocs std` 只抽 API 文档需要的部分，不复制书籍和不相关根页面。

## 2. API crate 目录

这些目录是 rustdoc 生成的 crate 文档，每个目录里有 `index.html`、`all.html`、模块/类型页面等。

| 目录 | 用途 | 默认复制 | 备注 |
|---|---|:---:|---|
| `std/` | Rust 标准库 API 文档，主体 | ✅ | 必需；约 119 MB |
| `core/` | `core` crate API 文档（`no_std` 基础） | ❌ | `--with-deps` 才带；约 252 MB，最大 |
| `alloc/` | `alloc` crate API 文档（堆分配类型） | ❌ | `--with-deps` 才带；约 31 MB |
| `proc_macro/` | `proc_macro` crate API 文档 | ❌ | `--with-deps` 才带；约 0.9 MB |
| `test/` | `test` crate API 文档 | ❌ | `--with-deps` 才带；约 1 MB |
| `std_detect/` | `std_detect` crate API 文档 | ❌ | `--with-deps` 才带；约 0.1 MB |

说明：

- `crates*.js` 里会列出这些 crate（本机是 `["alloc","core","proc_macro","std","std_detect","test"]`）。
- 只复制 `std/` 时，`core`/`alloc` 等链接和搜索结果会 404，这是“个人测试够用”的取舍。
- `--with-deps` 会读取 `crates*.js` 的 `ALL_CRATES`，复制其中除 `std` 外的所有 crate 目录。
- 不建议默认全带：`core/` 单独就 252 MB，整个包会接近 440 MB。

## 3. 书籍、指南、参考

这些不是 API 文档，默认不复制。

| 目录/文件 | 用途 |
|---|---|
| `book/` | The Rust Programming Language（《Rust 程序设计语言》） |
| `cargo/` | Cargo 手册 |
| `clippy/` | Clippy 文档 |
| `edition-guide/` | Edition 指南 |
| `embedded-book/` | Embedded Rust Book |
| `error_codes/` | Rust 错误码说明 |
| `nomicon/` | The Rustonomicon（ Unsafe Rust ） |
| `reference/` | The Rust Reference（语言参考） |
| `rust-by-example/` | Rust by Example |
| `rustc/` | rustc 文档 |
| `rustdoc/` | rustdoc 文档（含 `help.html` 里链接的手册） |
| `style-guide/` | Rust 风格指南 |
| `unstable-book/` | Unstable Book |

这些目录里也可能有 `index.html`，但它们不是本次要打包的 API 文档；复制会显著增大体积，且不属于 `std` 文档库的核心内容。

## 4. 共用资源

| 目录 | 用途 | 默认复制 | 备注 |
|---|---|:---:|---|
| `static.files/` | 所有页面共用的 CSS、JS、字体、图标、许可证 | ✅ | 必需；约 1.8 MB |
| `search.index/` | 搜索索引分片 + `root<version>.js` | ✅ | 必需；约 9.6 MB；文件名带版本后缀 |
| `trait.impl/` | trait 实现索引，按 crate 分目录 | ✅（存在时） | rustdoc 按需生成；约 1.7 MB |
| `type.impl/` | type/primitive 实现索引 | ✅（存在时） | rustdoc 按需生成；约 25.6 MB |
| `src/` | 源码 HTML，页面的 “Source” 链接指向这里 | ❌ / crate 默认 ✅ | std 约 86 MB；`--with-src` 才带 |

### 4.1 `search.index/`

- 里面是大量 `<hash>.js` 分片，以及 `root<version>.js`（本机 `root1.100.0.js`）。
- `std/index.html` 的 `data-resource-suffix="1.100.0"` 会决定加载哪个 root 文件。
- 必须整目录复制，不能只复制 `root*.js`。
- cargo doc 输出的 root 文件通常叫 `root.js`（无版本后缀）。
- 搜索索引包含所有 crate；只带 `std/` 时，搜到 `core`/`alloc` 条目会 404。

### 4.2 `trait.impl/` / `type.impl/`

- 不是固定生成的。没有 trait impl 的 crate 可能没有 `trait.impl/`。
- std 文档里这两个目录是存在的。
- 目录下按 crate 分子目录，例如 `trait.impl/std/`、`type.impl/std/`。
- 复制时整目录复制，保证 std 页面里 “Implementations” 等链接可用。
- 缺失时不要报错，直接跳过。

### 4.3 `src/` 与 `src-files*.js`

- `src/` 是源码 HTML；`src-files<version>.js` 是源码侧边栏数据。
- 只复制 `src/` 而不复制 `src-files*.js` 会导致源码页侧边栏异常；两者要一起复制。
- std 默认不带 `src/`（体积大）；`--with-src` 同时带 `src/` 和 `src-files*.js`。
- crate 文档默认带 `src/`（通常很小），`--no-src` 可关闭，同时跳过 `src-files*.js`。

## 5. 根文件

| 文件 | 用途 | 默认复制 | 备注 |
|---|---|:---:|---|
| `index.html` | Rust 官方文档 landing page（链接到 std/core/book 等） | ❌ | 不复制；结果根用 shell `index.html` |
| `help.html` | rustdoc 帮助页 | ✅ | 页面右上角 help 用 |
| `settings.html` | rustdoc 设置页 | ✅ | 页面设置入口用 |
| `crates<version>.js` | crate 列表（`window.ALL_CRATES`） | ✅ | 本机 `crates1.100.0.js`；必须 glob |
| `src-files<version>.js` | 源码侧边栏数据 | 随 `src/` | 本机 `src-files1.100.0.js`；必须 glob |
| `version_info.html` | 版本信息（`Rust 1.100.0`） | ❌ | 仅用于解析版本 |
| `.lock` | rustdoc 内部锁文件 | ❌（std）/ 保留（crate） | 0 字节，无害 |
| `favicon-*.png` / `favicon.svg` | 根 favicon | ❌ | 页面实际用 `static.files/` 里的带 hash 版本 |
| `rust.css` | 旧式根样式 | ❌ | 页面主要用 `static.files/` |
| `robots.txt` / `sitemap.txt` | 站点爬虫信息 | ❌ | 离线文档不需要 |
| `releases.html` / `releases.md` | 版本发布说明 | ❌ | 体积大，非 API |
| `complement-*.html` / `guide-*.html` / `intro.html` / `tutorial.html` / `grammar.html` / `reference.html` / `rust*.html` / `error-index.html` / `not_found.html` | 官方站点各种 landing/指南页 | ❌ | 不影响 std API 浏览 |

## 6. 文件名版本后缀

rustup 自带的 std 文档使用 rustdoc 的 `--resource-suffix`，所以：

```
crates1.100.0.js
src-files1.100.0.js
search.index/root1.100.0.js
```

cargo doc 默认不传 resource suffix：

```
crates.js
src-files.js
search.index/root.js
```

因此工具里所有匹配都必须用 glob / 前缀：

- `crates*.js`
- `src-files*.js`
- `search.index/root*.js`（整目录复制时自然包含）

不要硬编码 `1.100.0` 或 `crates.js`。

## 7. `rsdocs std` 的复制清单

默认：

```
std/
static.files/
trait.impl/        # 存在时
type.impl/         # 存在时
search.index/
help.html
settings.html
crates*.js
index.html         # 生成的 shell，不是源文件
```

`--with-src`：

```
src/
src-files*.js
```

`--with-deps`：

```
crates*.js 中 ALL_CRATES 列出的其它 crate 目录
（常见：alloc/ core/ proc_macro/ std_detect/ test/）
```

## 8. 为什么不是“整个 html 目录复制”

- 体积：`core/` 252 MB，`src/` 86 MB，书籍和指南也很大；默认 std 包约 150 MB，已经够个人离线查 API。
- 语义：书籍/指南不是 `std` API 文档，放在同一个文档库里会让阅读软件扫描到多个入口。
- 结构：结果库第一层只保留 `std/` 和共用资源，shell 才能稳定指向 `./std/index.html`。
- 需要完整跨 crate 链接时，用 `--with-deps`；需要源码时，用 `--with-src`。

## 9. 单 crate 文档

`cargo doc -p <crate> --no-deps` 的输出根通常包含：

```
<crate>/
search.index/
src/
static.files/
trait.impl/      # 有 impl 时
type.impl/       # 有 type impl 时
.lock
crates.js
help.html
settings.html
src-files.js
```

`rsdocs crate` 默认复制整个 `target/doc`，因此：

- 保留整体结构；
- 未来 rustdoc 新增文件也不会漏；
- `stdio_fixture/` 之类的额外目录会原样保留；
- `--no-src` 时只跳过 `src/` 和 `src-files*.js`。

结果根再加 shell `index.html`，指向 `./<crate>/index.html`。
