import { getGitPanelTab } from './git-panel';

describe('getGitPanelTab', () => {
  it('gives one non-preview tab per collection', () => {
    expect(getGitPanelTab('c1')).toEqual({ uid: 'c1-git', collectionUid: 'c1', type: 'git', preview: false });
  });
});
