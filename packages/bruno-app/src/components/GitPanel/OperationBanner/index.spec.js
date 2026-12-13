import React from 'react';
import { render, screen } from '@testing-library/react';
import { ThemeProvider } from 'styled-components';
import themes from 'themes/index';
import OperationBanner from './index';

test('outside conflicts stay visible after a stash conflict without merge actions', () => {
  const banner = (count) => (
    <ThemeProvider theme={themes.light}>
      <OperationBanner operation={null} conflictCount={0} conflictsOutsideScope={count} />
    </ThemeProvider>
  );
  const { rerender } = render(banner(1));
  expect(screen.getByRole('alert')).toHaveTextContent('1 conflicted file outside this folder');
  expect(screen.queryByRole('button')).toBeNull();
  rerender(banner(0));
  expect(screen.queryByRole('alert')).toBeNull();
});
