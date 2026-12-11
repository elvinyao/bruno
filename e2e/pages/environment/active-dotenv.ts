import { test, expect, Page } from '../../playwright';

const buildLocators = (page: Page) => ({
  trigger: () => page.getByTestId('active-dotenv-trigger'),
  option: (filename: string) => page.getByTestId(`active-dotenv-menu-${filename.toLowerCase()}`)
});

/**
 * Put a `.env*` file of the collection in use from the collection header (fork feature).
 * @param page - The page object
 * @param filename - e.g. `.env`, `.env.alice`
 */
export const selectActiveDotEnv = async (page: Page, filename: string) => {
  await test.step(`Use ${filename}`, async () => {
    const locators = buildLocators(page);
    await locators.trigger().click();
    await locators.option(filename).click();
    await expect(locators.trigger()).toHaveText(filename);
  });
};

/**
 * Assert the `.env*` file shown in use in the collection header.
 * @param page - The page object
 * @param filename - The file in use
 * @param state - `ok`, `none` (no .env) or `missing` (the picked file is gone)
 */
export const expectActiveDotEnv = async (page: Page, filename: string, state = 'ok') => {
  const trigger = buildLocators(page).trigger();
  await expect(trigger).toHaveText(filename);
  await expect(trigger).toHaveAttribute('data-state', state);
};
