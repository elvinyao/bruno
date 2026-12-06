import fs from 'node:fs';
import path from 'node:path';
import { test, expect, closeElectronApp, waitForReadyPage } from '../../playwright';
import {
  buildCommonLocators,
  openCollection,
  openCollectionFromDialog,
  switchWorkspace
} from '../../pages';
import {
  buildGitPanelLocators,
  openGitPanel,
  openWorkspaceGitPanel
} from '../../pages/git/git-panel';
import { readSnapshot } from '../../utils';
import { requireGit, runGit, setupRepos } from './helpers';

const workspaceFixture = path.join(__dirname, 'fixtures/workspace');
const workspaceUserData = path.join(__dirname, 'init-user-data');

const snapshotHasGitTab = (userDataPath: string) =>
  (readSnapshot(userDataPath)?.collections ?? []).some((collection: any) =>
    (collection?.tabs ?? []).some((tab: any) => tab?.type === 'git'));

test.describe('Git panel: workspace and restart', () => {
  test('the workspace Git tab shows the workspace repository', async ({ launchElectronApp, createTmpDir }) => {
    requireGit();
    const workspacePath = await createTmpDir('git-panel-workspace');
    await fs.promises.cp(workspaceFixture, workspacePath, { recursive: true });
    runGit(workspacePath, ['init']);
    runGit(workspacePath, ['symbolic-ref', 'HEAD', 'refs/heads/main']);

    const app = await launchElectronApp({ initUserDataPath: workspaceUserData, templateVars: { workspacePath } });
    try {
      const page = await waitForReadyPage(app);
      const gitPanel = buildGitPanelLocators(page);

      await test.step('open the Git tab of the workspace', async () => {
        await switchWorkspace(page, 'Git Panel WS');
        await openWorkspaceGitPanel(page);
      });

      await test.step('it lists the uncommitted workspace file', async () => {
        await expect(gitPanel.currentBranch()).toHaveText('main');
        await expect(gitPanel.fileRow('changes', 'workspace.yml')).toBeVisible();
        await expect(gitPanel.error()).toHaveCount(0);
      });
    } finally {
      await closeElectronApp(app);
    }
  });

  test('a Git tab restored after a restart reads the repository', async ({ launchElectronApp, createTmpDir }) => {
    requireGit();
    const collection = 'Git Panel Restart';
    const repos = setupRepos(await createTmpDir('git-panel-restart'), collection);
    const userDataPath = await createTmpDir('git-panel-restart-userdata');

    const first = await launchElectronApp({ userDataPath });
    try {
      await test.step('open the Git tab and let the snapshot save it', async () => {
        const page = await waitForReadyPage(first);
        await openCollectionFromDialog(page, first, repos.collectionA);
        await expect(buildCommonLocators(page).sidebar.collection(collection)).toBeVisible({ timeout: 30000 });
        await openGitPanel(page, collection);
        await expect(buildGitPanelLocators(page).currentBranch()).toHaveText('main');
        await expect.poll(() => snapshotHasGitTab(userDataPath), { timeout: 15000 }).toBe(true);
      });
    } finally {
      await closeElectronApp(first);
    }

    const second = await launchElectronApp({ userDataPath });
    try {
      const page = await waitForReadyPage(second);
      const gitPanel = buildGitPanelLocators(page);

      await test.step('the restored tab reads the repository', async () => {
        await openCollection(page, collection);
        await gitPanel.tab().click();
        await expect(gitPanel.currentBranch()).toHaveText('main');
        await expect(gitPanel.error()).toHaveCount(0);
      });

      await test.step('opening Git again reuses the restored tab', async () => {
        await openGitPanel(page, collection);
        await expect(gitPanel.tab()).toHaveCount(1);
      });
    } finally {
      await closeElectronApp(second);
    }
  });
});
