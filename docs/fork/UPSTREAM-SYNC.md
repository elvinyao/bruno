# 同步上游 usebruno/bruno

本仓库是 [usebruno/bruno](https://github.com/usebruno/bruno) 的长期 fork。同步上游用 **merge**，不用 rebase，避免改写已经推送的历史。

## 步骤

```bash
git remote add upstream https://github.com/usebruno/bruno.git   # 只需执行一次
git fetch upstream main
git checkout -b chore/upstream-sync-$(date +%Y%m%d)
git merge upstream/main
npm i --legacy-peer-deps && npm run setup
npm test --workspace=packages/bruno-app
npm test --workspace=packages/bruno-electron
```

## 解决冲突的原则

- 先接受上游的版本，再把下表里列出的接线点加回去
- fork 的功能尽量放在新文件里，这样冲突只会出现在接线点上

## 我们改过的上游文件（接线点）

每个功能合并进来时，把它改过的上游文件补到这张表里。

| 文件 | 功能 | 改了什么 |
|---|---|---|
| — | — | — |
