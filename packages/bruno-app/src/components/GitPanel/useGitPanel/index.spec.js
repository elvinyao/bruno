import { act, renderHook, waitFor } from '@testing-library/react';
import useGitPanel from './index';
import useGitQuery from '../useGitQuery';

describe('Git panel refresh', () => {
  const originalIpc = window.ipcRenderer;

  afterEach(() => {
    window.ipcRenderer = originalIpc;
  });

  test('refresh reloads the same diff without changing the IPC arguments', async () => {
    const invoke = jest.fn().mockResolvedValueOnce('before').mockResolvedValueOnce('after');
    window.ipcRenderer = { invoke };
    const args = { targetPath: '/repo', path: 'a', area: 'unstaged' };
    const { result, rerender } = renderHook((status) => useGitQuery('diff', args, 'error', status), { initialProps: {} });
    await waitFor(() => expect(result.current.data).toBe('before'));
    rerender({});
    await waitFor(() => expect(result.current.data).toBe('after'));
    expect(invoke).toHaveBeenLastCalledWith('renderer:git-panel:diff', args);
  });

  test('keeps independent edits until each conflict is resolved', async () => {
    const files = ['a', 'b'].map((path) => ({ path, conflicted: true }));
    window.ipcRenderer = { invoke: jest.fn().mockResolvedValue({ isRepo: true, files }) };
    const { result } = renderHook(() => useGitPanel('/repo'));
    await waitFor(() => expect(result.current.status).toBeTruthy());
    act(() => {
      result.current.editConflict('a', 'edited a');
      result.current.editConflict('b', '');
    });
    await act(() => result.current.refresh());
    expect(result.current.conflictDrafts.get('a')).toBe('edited a');
    expect(result.current.conflictDrafts.get('b')).toBe('');
    window.ipcRenderer.invoke.mockResolvedValue({ isRepo: true, files: [files[1]] });
    await act(() => result.current.refresh());
    expect([...result.current.conflictDrafts]).toEqual([['b', '']]);
  });
});
