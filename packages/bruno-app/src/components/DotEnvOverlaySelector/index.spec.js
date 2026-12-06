import React from 'react';
import { ThemeProvider } from 'styled-components';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import themes from 'themes/index';
import DotEnvOverlaySelector from './index';

jest.mock('react-hot-toast', () => ({ error: jest.fn() }));

jest.mock('ui/MenuDropdown', () => ({ items, selectedItemId, children }) => (
  <div>
    {children}
    <span data-testid="selected">{selectedItemId}</span>
    {items.map((item) => (
      <button key={item.id} data-testid={`dotenv-overlay-menu-${item.id}`} onClick={item.onClick}>
        {item.label}
      </button>
    ))}
  </div>
));

const renderSelector = (dotEnvFiles) =>
  render(
    <ThemeProvider theme={themes.light}>
      <DotEnvOverlaySelector collection={{ uid: 'c1', pathname: '/collections/c1', dotEnvFiles }} />
    </ThemeProvider>
  );

describe('DotEnvOverlaySelector', () => {
  let stored;

  beforeEach(() => {
    stored = null;
    window.ipcRenderer = {
      invoke: jest.fn((channel, collectionPath, filename) => {
        if (channel === 'renderer:dotenv-overlay:get') return Promise.resolve(stored);
        stored = filename;
        return Promise.resolve();
      })
    };
  });

  it('renders nothing while the collection has only .env', () => {
    const { container } = renderSelector([{ filename: '.env', variables: [], exists: true }]);
    expect(container).toBeEmptyDOMElement();
  });

  it('lists None and every .env.<name> file, and switches between them', async () => {
    renderSelector([
      { filename: '.env', variables: [], exists: true },
      { filename: '.env.alice', variables: [], exists: true },
      { filename: '.env.bob', variables: [], exists: true }
    ]);

    expect(screen.getByTestId('dotenv-overlay-trigger')).toHaveTextContent('.env');
    expect(screen.queryByTestId('dotenv-overlay-menu-.env')).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId('dotenv-overlay-menu-.env.bob'));
    await waitFor(() => expect(screen.getByTestId('dotenv-overlay-trigger')).toHaveTextContent('.env.bob'));
    expect(window.ipcRenderer.invoke).toHaveBeenCalledWith('renderer:dotenv-overlay:set', '/collections/c1', '.env.bob');
    expect(screen.getByTestId('selected')).toHaveTextContent('.env.bob');

    fireEvent.click(screen.getByTestId('dotenv-overlay-menu-none'));
    await waitFor(() => expect(window.ipcRenderer.invoke).toHaveBeenLastCalledWith('renderer:dotenv-overlay:set', '/collections/c1', null));
    await waitFor(() => expect(screen.getByTestId('selected')).toHaveTextContent('none'));
  });

  it('shows the stored choice', async () => {
    stored = '.env.alice';
    renderSelector([{ filename: '.env.alice', variables: [], exists: true }]);
    await waitFor(() => expect(screen.getByTestId('dotenv-overlay-trigger')).toHaveTextContent('.env.alice'));
  });

  it('keeps the choice and reports the error when the main process refuses it', async () => {
    const toast = require('react-hot-toast');
    renderSelector([{ filename: '.env.alice', variables: [], exists: true }]);
    window.ipcRenderer.invoke.mockImplementationOnce(() => Promise.reject(new Error('The collection is not open')));

    fireEvent.click(screen.getByTestId('dotenv-overlay-menu-.env.alice'));
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('The collection is not open'));
    expect(screen.getByTestId('dotenv-overlay-trigger')).toHaveTextContent(/^\.env$/);
  });
});
