import fs from 'node:fs';
import path from 'node:path';
import { test, expect } from '../../playwright';
import {
  buildCommonLocators,
  closeAllCollections,
  fillRequestUrl,
  openCollection,
  openCollectionFromDialog,
  openRequest,
  saveRequest
} from '../../pages';
import {
  buildGitPanelLocators,
  commitStaged,
  openGitPanel,
  pullBranch,
  stageFile
} from '../../pages/git/git-panel';
import { commitAll, pingBru, requireGit, runGit, setupRepos, writeFile } from './helpers';

const COLLECTION = 'Git Panel Conflict';

test.describe('Git panel: merge conflicts', () => {
  test.afterEach(async ({ page }) => {
    await closeAllCollections(page);
  });

  test('a conflicting pull is resolved in the app and the merge completes', async ({ page, electronApp, createTmpDir }) => {
    requireGit();
    const repos = setupRepos(await createTmpDir('git-panel-conflict'), COLLECTION);
    const locators = buildCommonLocators(page);
    const gitPanel = buildGitPanelLocators(page);

    await test.step('clone A pushes a change to the same line', async () => {
      writeFile(repos.a, 'collection/ping.bru', pingBru('https://example.com/from-a'));
      commitAll(repos.a, 'url from A');
      runGit(repos.a, ['push']);
    });

    await test.step('clone B commits its own change and pulls', async () => {
      await openCollectionFromDialog(page, electronApp, repos.collectionB);
      await expect(locators.sidebar.collection(COLLECTION)).toBeVisible({ timeout: 30000 });
      await openCollection(page, COLLECTION);
      await openRequest(page, COLLECTION, 'ping');
      await fillRequestUrl(page, 'https://example.com/from-b');
      await saveRequest(page);

      await openGitPanel(page, COLLECTION);
      await stageFile(page, 'collection/ping.bru');
      await commitStaged(page, 'url from B');
      await expect(gitPanel.ahead()).toHaveAttribute('data-count', '1');
      await pullBranch(page, 'merge');
    });

    await test.step('the conflict is reported, not swallowed', async () => {
      await expect(gitPanel.error()).toContainText('CONFLICT');
      await expect(gitPanel.operationBanner()).toHaveAttribute('data-operation', 'merge');
      await expect(gitPanel.continueButton()).toBeDisabled();
    });

    await test.step('take the incoming side and commit the merge', async () => {
      await gitPanel.fileRow('conflicts', 'collection/ping.bru').click();
      await expect(gitPanel.conflict()).toBeVisible();
      await gitPanel.useIncomingButton().click();
      await expect(gitPanel.fileRow('conflicts', 'collection/ping.bru')).toHaveCount(0);
      await gitPanel.continueButton().click();
      await expect(gitPanel.operationBanner()).toHaveCount(0);
    });

    await test.step('the merge commit holds the incoming change', async () => {
      await expect(gitPanel.ahead()).toHaveAttribute('data-count', '2');
      expect(runGit(repos.b, ['rev-list', '--merges', '-1', 'HEAD'])).not.toBe('');
      expect(fs.readFileSync(path.join(repos.collectionB, 'ping.bru'), 'utf8')).toContain('https://example.com/from-a');
    });
  });
});
