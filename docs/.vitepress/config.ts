import { defineConfig } from "vitepress";

const repository = process.env.GITHUB_REPOSITORY?.split("/")[1];
const isProjectPages = repository && !repository.endsWith(".github.io");
const base = process.env.GITHUB_ACTIONS && isProjectPages ? `/${repository}/` : "/";

export default defineConfig({
  title: "NaNaBigV",
  description: "本地单直播间的模拟观众互动与直播控场助手。",
  base,
  vite: {
    build: {
      target: "esnext",
    },
  },
  themeConfig: {
    nav: [
      { text: "概览", link: "/" },
      { text: "定位", link: "/product" },
      { text: "架构", link: "/architecture" },
      { text: "TODO", link: "/todo" },
      { text: "开发启动", link: "/guide/development" },
    ],
    sidebar: [
      {
        text: "文档",
        items: [
          { text: "概览", link: "/" },
          { text: "产品定位", link: "/product" },
          { text: "架构文档", link: "/architecture" },
          { text: "开发 TODO", link: "/todo" },
          { text: "开发启动", link: "/guide/development" },
          { text: "2026-12 整体检查", link: "/review-2026-12" },
        ],
      },
    ],
    socialLinks: [],
  },
});
