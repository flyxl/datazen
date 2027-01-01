# 官网已迁至独立仓库 datazen-site

官网不再存放在本仓库。落地页与博客页现在位于独立公开仓库
[`flyxl/datazen-site`](https://github.com/flyxl/datazen-site)，帮助文档
（手册）链接同样指向新域名：

- 上线地址: **https://flyxl.github.io/datazen-site/**
- 本地路径: 与本仓库同级的 `../datazen-site/`

本仓库只保留两类引用：README / 博客 / 产品文档里的截图改用新仓库的 raw
链接（`https://raw.githubusercontent.com/flyxl/datazen-site/main/assets/...`），
应用内的手册链接指向 `https://flyxl.github.io/datazen-site/manual.html`
（见 `crates/datazen-ui-api/src/docs_urls.rs` 与
`packages/frontend/src/lib/docsUrls.ts`）。

## 维护流程

在 `../datazen-site/` 中操作，细节见该仓库 README：

```bash
cd ../datazen-site
python3 -m http.server 8765          # 本地预览
pnpm install && pnpm check:seo       # SEO/i18n 结构检查（CI 同步执行）
DATAZEN_BLOG_DIR=$PWD/../datazen/docs/blogs/seo pnpm build:blog   # 博客需从本仓库 seo 源生成时
git add -A && git commit -m "..." && git push   # push main 即触发 Pages 发布
```

## 截图与演示视频素材

- 截图仍由本仓库的 E2E 捕获（`e2e/screenshots/site/`），用
  `node scripts/normalize-screenshots.mjs` 归一化后拷入 datazen-site 的
  `assets/screenshots/`；演示视频的 16:9 截图集写入其
  `assets/screenshots-video/`（该仓库 gitignore，不提交），再由该仓库的
  `scripts/build-demo-video.mjs` 合成。
- README 与本仓库文档引用的截图 URL 一律走新仓库 raw 链接；素材更新后
  链接路径不变（`assets/...`），直接 push 新仓库即可生效。

## 发布机制

`datazen-site` 仓库的 `pages.yml` 在 push 到 `main` 时以整仓为 artifact
部署 GitHub Pages；其 `ci.yml` 在每次 push / PR 时运行
`scripts/check-site-seo.mjs`。本仓库的 `pages.yml` 已删除，本仓库不再
启用 Pages。
