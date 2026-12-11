import React from 'react';
import { ThemeProvider } from 'styled-components';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import themes from 'themes/index';
import { resetActiveDotEnvFiles } from 'hooks/useActiveDotEnvFile';
import DotEnvFileInUse from 'components/DotEnvFileInUse';
import ActiveDotEnvSelector from './index';

const mockDispatch = jest.fn();
jest.mock('react-redux', () => ({ useDispatch: () => mockDispatch }));
jest.mock('react-hot-toast', () => ({ error: jest.fn() }));

jest.mock('ui/MenuDropdown', () => ({ items, selectedItemId, children }) => (
  <div>
    {children}
    <span data-testid="selected">{selectedItemId}</span>
    {items
      .filter((item) => !item.type || item.type === 'item')
      .map((item) => (
        <button key={item.id} data-testid={`active-dotenv-menu-${item.id}`} onClick={item.onClick}>
          {item.label}
        </button>
      ))}
  </div>
));

const file = (filename) => ({ filename, variables: [], exists: true });
const collectionWith = (filenames) => ({ uid: 'c1', pathname: '/collections/c1', dotEnvFiles: filenames.map(file) });

const renderWithTheme = (ui) => render(<ThemeProvider theme={themes.light}>{ui}</ThemeProvider>);
const trigger = () => screen.getByTestId('active-dotenv-trigger');

describe('ActiveDotEnvSelector', () => {
  let stored;
  let pushToRenderer;

  beforeEach(() => {
    resetActiveDotEnvFiles();
    mockDispatch.mockClear();
    stored = '.env';
    window.ipcRenderer = {
      on: jest.fn((channel, handler) => {
        if (channel === 'main:active-dotenv-update') pushToRenderer = handler;
        return () => {};
      }),
      invoke: jest.fn((channel, collectionUid, arg) => {
        if (channel === 'renderer:active-dotenv:get') return Promise.resolve(stored);
        stored = arg;
        return Promise.resolve(arg);
      })
    };
  });

  it('shows .env when only .env exists', async () => {
    renderWithTheme(<ActiveDotEnvSelector collection={collectionWith(['.env'])} />);
    expect(trigger()).toHaveTextContent('.env');
    expect(trigger()).toHaveAttribute('data-state', 'ok');
    await waitFor(() => expect(window.ipcRenderer.invoke).toHaveBeenCalledWith('renderer:active-dotenv:get', 'c1', '/collections/c1'));
  });

  it('stays visible with no .env file at all', () => {
    renderWithTheme(<ActiveDotEnvSelector collection={{ uid: 'c1', pathname: '/collections/c1' }} />);
    expect(trigger()).toHaveAttribute('data-state', 'none');
  });

  it('lists every .env file and switches between them', async () => {
    renderWithTheme(<ActiveDotEnvSelector collection={collectionWith(['.env', '.env.alice', '.env.bob'])} />);

    fireEvent.click(screen.getByTestId('active-dotenv-menu-.env.bob'));
    await waitFor(() => expect(trigger()).toHaveTextContent('.env.bob'));
    expect(window.ipcRenderer.invoke).toHaveBeenCalledWith('renderer:active-dotenv:set', 'c1', '.env.bob');
    expect(screen.getByTestId('selected')).toHaveTextContent('.env.bob');

    fireEvent.click(screen.getByTestId('active-dotenv-menu-.env'));
    await waitFor(() => expect(trigger()).toHaveTextContent(/^\.env$/));
  });

  it('shows the stored choice and turns red when that file is gone', async () => {
    stored = '.env.alice';
    renderWithTheme(<ActiveDotEnvSelector collection={collectionWith(['.env'])} />);

    await waitFor(() => expect(trigger()).toHaveTextContent('.env.alice'));
    expect(trigger()).toHaveAttribute('data-state', 'missing');
    expect(screen.getByTestId('active-dotenv-menu-.env.alice')).toHaveTextContent('.env.alice (missing)');
  });

  it('follows a switch pushed by the main process', async () => {
    renderWithTheme(<ActiveDotEnvSelector collection={collectionWith(['.env', '.env.alice'])} />);
    await waitFor(() => expect(window.ipcRenderer.invoke).toHaveBeenCalled());

    act(() => pushToRenderer({ collectionUid: 'c1', filename: '.env.alice' }));
    expect(trigger()).toHaveTextContent('.env.alice');
  });

  it('keeps the file in use and reports the error when the main process refuses the switch', async () => {
    const toast = require('react-hot-toast');
    renderWithTheme(<ActiveDotEnvSelector collection={collectionWith(['.env', '.env.alice'])} />);
    await waitFor(() => expect(window.ipcRenderer.invoke).toHaveBeenCalled());
    window.ipcRenderer.invoke.mockImplementationOnce(() => Promise.reject(new Error('The collection is not open')));

    fireEvent.click(screen.getByTestId('active-dotenv-menu-.env.alice'));
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('The collection is not open'));
    expect(trigger()).toHaveTextContent(/^\.env$/);
  });

  it('opens the environment settings from Manage .env files', () => {
    renderWithTheme(<ActiveDotEnvSelector collection={collectionWith(['.env'])} />);
    fireEvent.click(screen.getByTestId('active-dotenv-menu-manage-dotenv-files'));
    expect(mockDispatch).toHaveBeenCalledWith(
      expect.objectContaining({ payload: expect.objectContaining({ type: 'environment-settings', collectionUid: 'c1' }) })
    );
  });

  it('keeps the .env Files list marker in step with the header switcher', async () => {
    const collection = collectionWith(['.env', '.env.alice']);
    renderWithTheme(
      <>
        <ActiveDotEnvSelector collection={collection} />
        <DotEnvFileInUse collection={collection} filename=".env" />
        <DotEnvFileInUse collection={collection} filename=".env.alice" />
      </>
    );

    expect(screen.getAllByTestId('dotenv-file-in-use')).toHaveLength(1);
    fireEvent.click(screen.getByTestId('dotenv-file-use'));
    await waitFor(() => expect(trigger()).toHaveTextContent('.env.alice'));
    expect(window.ipcRenderer.invoke).toHaveBeenCalledWith('renderer:active-dotenv:set', 'c1', '.env.alice');
    expect(screen.getAllByTestId('dotenv-file-use')).toHaveLength(1);
  });
});
