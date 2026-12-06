# 架构决策记录（ADR）

这里记录 fork 里影响长期结构的决策：模块边界、落盘格式、状态放在哪里、fork 功能怎样接到上游代码上。功能本身的行为写在 `docs/fork/specs/`。

- 用 `/adr <slug>` 起草，文件名是 `NNNN-<slug>.md`，四位编号顺延
- 新建的 ADR 状态一律是 `Proposed`，只有维护者能改成 `Accepted`、`Rejected` 或 `Superseded by NNNN`
- 每份 ADR 至少比较两种方案，写明对上游合并的影响，并给出一条可执行的验证规则

| 编号 | 标题 | 状态 | 日期 |
|---|---|---|---|
