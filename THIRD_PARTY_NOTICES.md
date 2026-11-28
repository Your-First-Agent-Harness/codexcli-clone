# 第三方署名与研究来源

## 主要研究对象

- 名称:Codex CLI(Rust 实现)
- 仓库:https://github.com/openai/codex
- 许可证:Apache License 2.0(D0 于 2026-11-28 核验 LICENSE 文件)
- 研究 pin:tag `rust-v0.172.0`
- 关系:本项目为独立净室实现,未复制其源码;仅学习架构、线协议行为与接口契约

## Apache-2.0 要点与商标

- 派生作品须保留版权声明、LICENSE 副本与 NOTICE;修改文件须标注变更。harness-rs 自身以 Apache-2.0 发布(见 LICENSE),后续如引入 NOTICE 文件在此登记。
- "OpenAI"、"Codex" 名称与 logo 不在 Apache 许可授权范围内,本项目不使用其商标,对外名称为 harness-rs。
- JSON 线协议属于功能性事实,可按公开规范独立实现。

## 依赖 SBOM-lite

Day 1 骨架零外部依赖(仅 Rust std)。后续引入 tokio、reqwest、ratatui、serde 等时逐项登记。

| 依赖 | 版本 | 许可证 | 用途 | 引入日 |
|---|---|---|---|---|
| (暂无) | — | — | — | — |
