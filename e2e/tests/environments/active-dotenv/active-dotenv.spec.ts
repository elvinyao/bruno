import fs from 'fs';
import path from 'path';
import { test, closeElectronApp, waitForReadyPage } from '../../../playwright';
import { openCollectionFromDialog, openRequest, sendRequest, expectResponseContains } from '../../../pages';
import { selectActiveDotEnv, expectActiveDotEnv } from '../../../pages/environment/active-dotenv';

const COLLECTION_NAME = 'active-dotenv';

// The collection's Basic Auth reads {{process.env.API_USER}} and {{process.env.API_PASS}}; the echo
// request inherits it. Each .env* file holds the same keys with another account.
const AUTH = {
  shared: 'Basic c2hhcmVkOnNoYXJlZC1wYXNz',
  alice: 'Basic YWxpY2U6YWxpY2UtcGFzcw==',
  bob: 'Basic Ym9iOmJvYi1wYXNz'
};

test.describe('Active .env file per collection', () => {
  test('switches the Basic Auth account with the .env file in use and keeps it across a restart', async ({
    launchElectronApp,
    createTmpDir,
    collectionFixturePath
  }) => {
    const userDataPath = await createTmpDir('active-dotenv-userdata');
    let app = await launchElectronApp({ userDataPath });
    let page = await waitForReadyPage(app);

    await test.step('Open the collection and its request', async () => {
      await openCollectionFromDialog(page, app, collectionFixturePath!);
      await openRequest(page, COLLECTION_NAME, 'echo');
      await expectActiveDotEnv(page, '.env');
    });

    await test.step('.env is in use by default', async () => {
      await sendRequest(page, 200);
      await expectResponseContains(page, [AUTH.shared]);
    });

    await test.step('.env.alice and .env.bob each send their own account', async () => {
      await selectActiveDotEnv(page, '.env.alice');
      await sendRequest(page, 200);
      await expectResponseContains(page, [AUTH.alice]);

      await selectActiveDotEnv(page, '.env.bob');
      await sendRequest(page, 200);
      await expectResponseContains(page, [AUTH.bob]);
    });

    await test.step('The choice survives a restart', async () => {
      await closeElectronApp(app);
      app = await launchElectronApp({ userDataPath });
      page = await waitForReadyPage(app);
      await openRequest(page, COLLECTION_NAME, 'echo');

      await expectActiveDotEnv(page, '.env.bob');
      await sendRequest(page, 200);
      await expectResponseContains(page, [AUTH.bob]);
    });

    await test.step('Deleting the file in use turns the switcher red', async () => {
      fs.rmSync(path.join(collectionFixturePath!, '.env.bob'));
      await expectActiveDotEnv(page, '.env.bob', 'missing');
      await selectActiveDotEnv(page, '.env');
      await sendRequest(page, 200);
      await expectResponseContains(page, [AUTH.shared]);
    });

    await closeElectronApp(app);
  });
});
