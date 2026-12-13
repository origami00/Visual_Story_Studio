# 大型项目复验

在 `apps/desktop` 安装锁定依赖后运行。独立的 Cargo target 可避免并行工作树互相复用迁移器构建产物。浏览器使用 `CHROMIUM_PATH`、`VSS_EDGE_PATH` 或现有 Playwright 浏览器。

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml large_project_tests::snapshot_validates
cargo test --locked --manifest-path src-tauri/Cargo.toml large_project_tests::native_profile -- --ignored --exact --nocapture
VSS_LARGE_PROJECT_SCALE=extended cargo test --locked --manifest-path src-tauri/Cargo.toml large_project_tests::native_profile -- --ignored --exact --nocapture
CHROMIUM_PATH=/usr/bin/chromium node tests/large-project-flow.mjs
```

每次运行生成独立的临时 SQLite 项目。标准规模含 8 部作品、288 章、48 份十二行剧本，扩展规模含 12 部作品、960 章、96 份十二行剧本。当前作品有一行十万 Unicode 字符，含增补平面字符。其他章节包含重复的精确搜索词和 CRLF 换行。批量生成正文采用真实表和外键。后续编辑、收据、历史、故事骨架和剧本保存走桌面应用使用的服务。

原生程序输出 `LARGE_PROJECT` JSON。五次读取均重新打开磁盘连接，计时区间覆盖项目投影。基准另报序列化响应字节数、历史读取和 Linux 进程峰值常驻内存。浏览器程序输出 `LARGE_PROJECT_BROWSER` JSON。它实际输入十二次文字，等待输入事件后的第二个动画帧，记录 Chrome CPU 样本和 JS 堆，保存后重开核对正文，跨章查找并分页定位，创建故事节点，再次重开，预览历史，并保存重开剧本。管道耗时含测试进程间传输。

## 云端观测

Linux x86_64、Rust 1.100.0 测试构建、Chromium 156，容器配额 4 CPU / 16 GiB。其他任务共享该机器，时间取值会随负载变化。确定性回归检查每次项目快照只分类文稿目录一次，并验证损坏的兄弟文稿会被发现。

| 原生指标 | 标准规模，改动前 | 标准规模，改动后 | 扩展规模，改动后 |
| --- | ---: | ---: | ---: |
| 每次打开的完整目录分类次数 | 50 | 1 | 1 |
| 五次项目投影，中位数 | 337.0 ms | 108.9 ms | 425.0 ms |
| 序列化响应 | 1,920,974 B | 1,920,974 B | 5,656,686 B |
| 原生进程峰值 RSS | 21.7 MiB | 21.2 MiB | 27.6 MiB |

源数据库分别含 1,799,145 和 5,262,753 字节正文。原生基线可在提交 `04a05be` 重跑。每次加载依然校验当前项目的全部文稿，剧本复用同一只读事务中的目录分类结果。

标准规模的两轮 Chromium 采样均包含原生目录优化。第一轮使用原有字数算法，第二轮使用按不可变章节共享的计数结果。

| 十二次长行输入 | 原有计数 | 共享计数 |
| --- | ---: | ---: |
| `settings.count` 的独占采样累计时间 | 276.1 ms | 112.5 ms |
| 从 input 到第二个动画帧，p50 / p95 | 219.4 / 551.6 ms | 404.6 / 554.7 ms |
| 首次打开后的 JS 已用堆 | 17.3 MiB | 16.2 MiB |
| 剧本保存并重开后的 JS 已用堆 | 43.7 MiB | 40.5 MiB |

浏览器采样期间的机器负载不同，第二轮十二次输入期间触发了多次自动保存。帧延迟未呈现一致改善。采样时间按 Chrome 归属到函数的时间间隔累加，堆值为当时快照，未强制垃圾回收。程序退出前关闭并重开 SQLite，验证所有未编辑章节的标识、顺序、原始正文字节摘要及外键。Windows 桌面宿主的端到端延迟需要在对应系统测量。

最后一次标准规模复跑增加了等待编辑器确认保存的断言。36 次真实服务请求完成后，十二次输入到第二帧为 p50 112.4 ms、p95 136.3 ms，计数独占采样为 11.5 ms。应用首开 6.80 s，关闭数据库连接并重开 3.17 s，手动保存至确认 244 ms，搜索全作品 637 ms，创建骨架节点 881 ms，历史列表和预览 2.24 s。三次 Chromium 运行之间的波动也体现在两次使用相同产品代码的样本中。
