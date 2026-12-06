// Fork feature: Git panel (docs/fork/specs/git-panel.md). One Git tab per collection.
export const getGitPanelTab = (collectionUid) => ({
  uid: `${collectionUid}-git`,
  collectionUid,
  type: 'git',
  preview: false
});
