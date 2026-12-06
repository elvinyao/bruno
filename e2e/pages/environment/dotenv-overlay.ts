import { test, expect, Page } from '../../playwright';

const buildLocators = (page: Page) => ({
  trigger: () => page.getByTestId('dotenv-overlay-trigger'),
  option: (id: string) => page.getByTestId(`dotenv-overlay-menu-${id.toLowerCase()}`)
});

/**
 * Pick the `.env.<name>` file layered over `.env`, or `null` for None.
 * @param page - The page object
 * @param filename - e.g. `.env.alice`, or null to clear the choice
 */
export const selectDotEnvOverlay = async (page: Page, filename: string | null) => {
  await test.step(`Select .env overlay ${filename ?? 'None'}`, async () => {
    const locators = buildLocators(page);
    await locators.trigger().click();
    await locators.option(filename ?? 'none').click();
    await expect(locators.trigger()).toHaveText(filename ?? '.env');
  });
};

/**
 * Assert the `.env` overlay shown in the collection header.
 * @param page - The page object
 * @param label - The picked file name, or `.env` when none is picked
 */
export const expectDotEnvOverlay = async (page: Page, label: string) => {
  await expect(buildLocators(page).trigger()).toHaveText(label);
};
