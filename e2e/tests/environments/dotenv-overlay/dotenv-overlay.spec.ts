import { test, expect, closeElectronApp, waitForReadyPage } from '../../../playwright';
import { openCollectionFromDialog, openRequest, sendRequest, expectResponseContains } from '../../../pages';
import { buildDotEnvOverlayLocators, selectDotEnvOverlay } from '../../../pages/environment/dotenv-overlay';

const COLLECTION_NAME = 'dotenv-overlay';

// The fixture's .env holds TOKEN=shared-token and REGION=eu-west; .env.alice overrides TOKEN only,
// .env.bob overrides both. The echo request sends both values in its body.
test.describe('Switchable .env overlay', () => {
  test('layers the picked .env file over .env and keeps the choice across a restart', async ({
    launchElectronApp,
    createTmpDir,
    collectionFixturePath
  }) => {
    const userDataPath = await createTmpDir('dotenv-overlay-userdata');
    let app = await launchElectronApp({ userDataPath });
    let page = await waitForReadyPage(app);

    await test.step('Open the collection and its request', async () => {
      await openCollectionFromDialog(page, app, collectionFixturePath!);
      await openRequest(page, COLLECTION_NAME, 'echo');
      await expect(buildDotEnvOverlayLocators(page).trigger()).toHaveText('.env');
    });

    await test.step('Only .env applies while nothing is picked', async () => {
      await sendRequest(page, 200);
      await expectResponseContains(page, ['shared-token', 'eu-west']);
    });

    await test.step('.env.alice overrides TOKEN and keeps REGION from .env', async () => {
      await selectDotEnvOverlay(page, '.env.alice');
      await expect(buildDotEnvOverlayLocators(page).trigger()).toHaveText('.env.alice');
      await sendRequest(page, 200);
      await expectResponseContains(page, ['alice-token', 'eu-west']);
    });

    await test.step('.env.bob overrides both', async () => {
      await selectDotEnvOverlay(page, '.env.bob');
      await expect(buildDotEnvOverlayLocators(page).trigger()).toHaveText('.env.bob');
      await sendRequest(page, 200);
      await expectResponseContains(page, ['bob-token', 'us-east']);
    });

    await test.step('None goes back to .env', async () => {
      await selectDotEnvOverlay(page, null);
      await expect(buildDotEnvOverlayLocators(page).trigger()).toHaveText('.env');
      await sendRequest(page, 200);
      await expectResponseContains(page, ['shared-token', 'eu-west']);
    });

    await test.step('The choice survives a restart', async () => {
      await selectDotEnvOverlay(page, '.env.bob');
      await expect(buildDotEnvOverlayLocators(page).trigger()).toHaveText('.env.bob');
      await closeElectronApp(app);

      app = await launchElectronApp({ userDataPath });
      page = await waitForReadyPage(app);
      await openRequest(page, COLLECTION_NAME, 'echo');

      await expect(buildDotEnvOverlayLocators(page).trigger()).toHaveText('.env.bob');
      await sendRequest(page, 200);
      await expectResponseContains(page, ['bob-token', 'us-east']);
    });

    await closeElectronApp(app);
  });
});
