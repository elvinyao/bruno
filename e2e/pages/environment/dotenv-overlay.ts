import { test, Page } from '../../playwright';

export const buildDotEnvOverlayLocators = (page: Page) => ({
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
    const locators = buildDotEnvOverlayLocators(page);
    const option = locators.option(filename ?? 'none');
    await locators.trigger().click();
    await option.click();
    await option.waitFor({ state: 'hidden' });
  });
};
