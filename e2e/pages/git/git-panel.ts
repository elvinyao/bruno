import { Locator, Page, test } from '../../playwright';
import { buildSidebarLocators } from '../sidebar/collection-tree';

// Locators and actions for the Git panel tab (components/GitPanel)
export const buildGitPanelLocators = (page: Page) => {
  const panel = (): Locator => page.getByTestId('git-panel');
  const fileRow = (area: 'staged' | 'changes' | 'conflicts', filePath: string): Locator =>
    panel().locator(`[data-testid="git-file-row"][data-area="${area}"][data-path="${filePath}"]`);
  const branchesModal = (): Locator =>
    page.locator('.bruno-modal-card').filter({ has: page.locator('.bruno-modal-header-title', { hasText: 'Branches' }) });

  return {
    panel,
    fileRow,
    stagedRows: (): Locator => panel().locator('[data-testid="git-file-row"][data-area="staged"]'),
    currentBranch: (): Locator => panel().getByTestId('git-current-branch'),
    ahead: (): Locator => panel().getByTestId('git-ahead'),
    behind: (): Locator => panel().getByTestId('git-behind'),
    error: (): Locator => panel().getByTestId('git-error'),
    operationBanner: (): Locator => panel().getByTestId('git-operation-banner'),
    noChanges: (): Locator => panel().getByTestId('git-no-changes'),
    commitMessage: (): Locator => panel().getByTestId('git-commit-message'),
    commitButton: (): Locator => panel().getByTestId('git-commit'),
    pushButton: (): Locator => panel().getByTestId('git-push'),
    fetchButton: (): Locator => panel().getByTestId('git-fetch'),
    pullButton: (): Locator => panel().getByTestId('git-pull'),
    pullMenuItem: (mode: 'merge' | 'rebase'): Locator => page.getByTestId(`git-pull-menu-pull-${mode}`),
    branchButton: (): Locator => panel().getByTestId('git-branch-button'),
    stashMessage: (): Locator => panel().getByTestId('git-stash-message'),
    stashPushButton: (): Locator => panel().getByTestId('git-stash-push'),
    stashItems: (): Locator => panel().getByTestId('git-stash-item'),
    diff: (): Locator => panel().getByTestId('git-diff'),
    conflict: (): Locator => panel().getByTestId('git-conflict'),
    useIncomingButton: (): Locator => panel().getByTestId('git-use-incoming'),
    continueButton: (): Locator => panel().getByTestId('git-continue'),
    branchesModal,
    newBranchName: (): Locator => branchesModal().getByTestId('git-new-branch-name'),
    createBranchButton: (): Locator => branchesModal().getByTestId('git-create-branch-confirm'),
    branchRow: (name: string): Locator => page.locator(`[data-testid="git-branch-item"][data-branch="${name}"]`),
    // The prompt shown when switching branches with uncommitted changes
    stashAndSwitchButton: (): Locator => page.getByTestId('git-stash-and-switch-submit-btn'),
    tab: (): Locator => page.locator('.request-tab').filter({ hasText: 'Git' })
  };
};

export const openGitPanel = async (page: Page, collectionName: string) => {
  await test.step(`Open the Git panel of "${collectionName}"`, async () => {
    const sidebar = buildSidebarLocators(page);
    const menu = sidebar.rowMenu(collectionName, 'collection');
    await sidebar.collectionRow(collectionName).hover();
    await menu.trigger().waitFor({ state: 'visible' });
    await menu.trigger().click();
    await menu.item('git').click();
    await buildGitPanelLocators(page).panel().waitFor({ state: 'visible' });
  });
};

export const openWorkspaceGitPanel = async (page: Page) => {
  await test.step('Open the workspace Git panel', async () => {
    const sidebar = buildSidebarLocators(page);
    await sidebar.collectionsActionsMenu().click();
    await page.getByTestId('collections-header-actions-menu-workspace-git').click();
    await buildGitPanelLocators(page).panel().waitFor({ state: 'visible' });
  });
};

export const stageFile = async (page: Page, filePath: string) => {
  await test.step(`Stage ${filePath}`, async () => {
    const { fileRow } = buildGitPanelLocators(page);
    const row = fileRow('changes', filePath);
    await row.hover();
    await row.getByTestId('git-stage').click();
    await fileRow('staged', filePath).waitFor({ state: 'visible' });
  });
};

export const commitStaged = async (page: Page, message: string) => {
  await test.step(`Commit "${message}"`, async () => {
    const locators = buildGitPanelLocators(page);
    await locators.commitMessage().fill(message);
    await locators.commitButton().click();
    // A commit takes every staged file, so the staged list empties once it lands
    await locators.stagedRows().first().waitFor({ state: 'detached' });
  });
};

export const pushBranch = async (page: Page) => {
  await test.step('Push', async () => {
    const locators = buildGitPanelLocators(page);
    await locators.pushButton().click();
    await locators.ahead().and(page.locator('[data-count="0"]')).waitFor({ state: 'visible' });
  });
};

export const fetchRemote = async (page: Page) => {
  await test.step('Fetch', async () => {
    await buildGitPanelLocators(page).fetchButton().click();
  });
};

export const pullBranch = async (page: Page, mode: 'merge' | 'rebase') => {
  await test.step(`Pull (${mode})`, async () => {
    const locators = buildGitPanelLocators(page);
    await locators.pullButton().click();
    await locators.pullMenuItem(mode).click();
  });
};

export const openBranches = async (page: Page) => {
  await test.step('Open the branches dialog', async () => {
    const locators = buildGitPanelLocators(page);
    await locators.branchButton().click();
    await locators.branchesModal().waitFor({ state: 'visible' });
  });
};

export const createBranch = async (page: Page, name: string) => {
  await test.step(`Create branch ${name}`, async () => {
    await openBranches(page);
    const locators = buildGitPanelLocators(page);
    await locators.newBranchName().fill(name);
    await locators.createBranchButton().click();
    await locators.currentBranch().filter({ hasText: name }).waitFor({ state: 'visible' });
  });
};

export const requestBranchSwitch = async (page: Page, name: string) => {
  await test.step(`Switch to branch ${name}`, async () => {
    await openBranches(page);
    await buildGitPanelLocators(page).branchRow(name).getByTestId('git-branch-switch').click();
  });
};

export const stashChanges = async (page: Page, message: string) => {
  await test.step(`Stash "${message}"`, async () => {
    const locators = buildGitPanelLocators(page);
    await locators.stashMessage().fill(message);
    await locators.stashPushButton().click();
  });
};

export const popLatestStash = async (page: Page) => {
  await test.step('Pop the latest stash', async () => {
    await buildGitPanelLocators(page).stashItems().first().getByTestId('git-stash-pop').click();
  });
};
