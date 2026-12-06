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
  createBranch,
  openGitPanel,
  popLatestStash,
  requestBranchSwitch,
  stashChanges
} from '../../pages/git/git-panel';
import { currentGitBranch, requireGit, setupRepos } from './helpers';

const readPing = (collectionPath: string) => fs.readFileSync(path.join(collectionPath, 'ping.bru'), 'utf8');

test.describe('Git panel: branches and stash', () => {
  test.afterEach(async ({ page }) => {
    await closeAllCollections(page);
  });

  test('create and switch branches, stashing uncommitted work on the way', async ({ page, electronApp, createTmpDir }) => {
    requireGit();
    const collection = 'Git Panel Branches';
    const repos = setupRepos(await createTmpDir('git-panel-branches'), collection);
    const locators = buildCommonLocators(page);
    const gitPanel = buildGitPanelLocators(page);

    await test.step('create feature/x from the Git tab', async () => {
      await openCollectionFromDialog(page, electronApp, repos.collectionA);
      await expect(locators.sidebar.collection(collection)).toBeVisible({ timeout: 30000 });
      await openCollection(page, collection);
      await openGitPanel(page, collection);

      await createBranch(page, 'feature/x');
      await expect(gitPanel.currentBranch()).toHaveText('feature/x');
      expect(currentGitBranch(repos.a)).toBe('feature/x');
    });

    await test.step('switching to main with a saved edit stashes it', async () => {
      await openRequest(page, collection, 'ping');
      await fillRequestUrl(page, 'https://example.com/on-feature');
      await saveRequest(page);
      await openGitPanel(page, collection);

      await requestBranchSwitch(page, 'main');
      await gitPanel.stashAndSwitchButton().click();
      await expect(gitPanel.currentBranch()).toHaveText('main');
      expect(currentGitBranch(repos.a)).toBe('main');
      await expect(gitPanel.stashItems()).toHaveCount(1);
      expect(readPing(repos.collectionA)).toContain('https://example.com/ping');
    });

    await test.step('back on feature/x, popping the stash restores the edit', async () => {
      await requestBranchSwitch(page, 'feature/x');
      await expect(gitPanel.currentBranch()).toHaveText('feature/x');
      await popLatestStash(page);
      await expect(gitPanel.stashItems()).toHaveCount(0);
      expect(readPing(repos.collectionA)).toContain('https://example.com/on-feature');
    });
  });

  test('stash changes and pop them back', async ({ page, electronApp, createTmpDir }) => {
    requireGit();
    const collection = 'Git Panel Stash';
    const repos = setupRepos(await createTmpDir('git-panel-stash'), collection);
    const locators = buildCommonLocators(page);
    const gitPanel = buildGitPanelLocators(page);

    await test.step('save an edit to the request', async () => {
      await openCollectionFromDialog(page, electronApp, repos.collectionA);
      await expect(locators.sidebar.collection(collection)).toBeVisible({ timeout: 30000 });
      await openCollection(page, collection);
      await openRequest(page, collection, 'ping');
      await fillRequestUrl(page, 'https://example.com/stashed');
      await saveRequest(page);
    });

    await test.step('stashing clears the working tree', async () => {
      await openGitPanel(page, collection);
      await expect(gitPanel.fileRow('changes', 'collection/ping.bru')).toBeVisible();
      await stashChanges(page, 'half-done url change');
      await expect(gitPanel.stashItems()).toHaveCount(1);
      await expect(gitPanel.stashItems().first()).toContainText('half-done url change');
      await expect(gitPanel.noChanges()).toBeVisible();
      expect(readPing(repos.collectionA)).toContain('https://example.com/ping');
    });

    await test.step('popping brings the edit back', async () => {
      await popLatestStash(page);
      await expect(gitPanel.stashItems()).toHaveCount(0);
      await expect(gitPanel.fileRow('changes', 'collection/ping.bru')).toBeVisible();
      expect(readPing(repos.collectionA)).toContain('https://example.com/stashed');
    });
  });
});
