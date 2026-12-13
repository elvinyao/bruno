import React from 'react';
import { fireEvent, render, screen } from '@testing-library/react';
import { ThemeProvider } from 'styled-components';
import themes from 'themes/index';
import useGitQuery from '../useGitQuery';
import BranchesModal from './index';

jest.mock('../useGitQuery', () => jest.fn());
jest.mock('components/Portal', () => ({ children }) => children);
jest.mock('components/Modal', () => ({ children, handleConfirm, confirmDisabled, confirmText }) => (
  <div>
    {children}
    {handleConfirm && <button data-testid="confirm" disabled={confirmDisabled} onClick={handleConfirm}>{confirmText}</button>}
  </div>
));
jest.mock('components/Dropdown', () => ({ icon, children }) => <div>{icon}{children}</div>);

const checkOutRemote = (trackingNames) => {
  const run = jest.fn().mockResolvedValue({ ok: true });
  const local = [
    { name: 'main', upstreamRef: 'refs/remotes/origin/main' },
    ...trackingNames.map((name) => ({ name, upstream: 'remotes/other/main', upstreamRef: 'refs/remotes/other/main' }))
  ];
  useGitQuery.mockReturnValue({ data: { current: 'main', local, remote: ['other/main'] } });
  render(
    <ThemeProvider theme={themes.light}>
      <BranchesModal status={{}} run={run} confirmDrafts={(label, action) => action()} onClose={jest.fn()} />
    </ThemeProvider>
  );
  fireEvent.click(screen.getByText('Check out'));
  return run;
};

test('reuses a differently named tracking branch even when the short upstream is ambiguous', () => {
  const run = checkOutRemote(['mirror-main']);
  expect(run).toHaveBeenCalledWith('checkout', { name: 'other/main', localName: 'mirror-main', remote: true }, expect.anything());
});

test('asks which local branch to use when several track the same remote', () => {
  const run = checkOutRemote(['mirror-main', 'review']);
  expect(run).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('option', { name: 'review' }));
  fireEvent.click(screen.getByTestId('confirm'));
  expect(run).toHaveBeenCalledWith('checkout', { name: 'other/main', localName: 'review', remote: true }, expect.anything());
});
