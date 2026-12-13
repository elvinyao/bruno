import React from 'react';
import get from 'lodash/get';
import { useSelector } from 'react-redux';
import Button from 'ui/Button';
import CodeEditor from 'components/CodeEditor';
import { useTheme } from 'providers/Theme';
import useGitQuery from '../useGitQuery';
import { conflictLabels } from '../utils';

const editorMode = (filePath) => (filePath.endsWith('.json') ? 'application/ld+json' : filePath.endsWith('.yml') || filePath.endsWith('.yaml') ? 'yaml' : 'text/plain');

const ConflictResolver = ({ targetPath, filePath, version, editedContent, onEdit, busyAction, run }) => {
  const { displayedTheme } = useTheme();
  const preferences = useSelector((state) => state.app.preferences);
  const { data: conflict, error } = useGitQuery('conflict', { targetPath, path: filePath }, 'Could not read the conflict');

  if (error) return <div className="p-4 text-sm" data-testid="git-conflict-error">{error}</div>;
  if (!conflict) return <div className="p-4 text-sm opacity-70">Loading conflict…</div>;
  if (conflict.version !== version) {
    return <div className="p-4 text-sm" role="alert">The conflict changed. Refresh the Git panel to review it.</div>;
  }

  const content = editedContent ?? (conflict.content || '');
  const labels = conflictLabels(conflict.operation);
  const resolve = (choice) => run('resolve-conflict', { path: filePath, version, choice, ...(choice === 'content' ? { content } : {}) }, { successMessage: 'Marked as resolved' });

  return (
    <div className="flex flex-col h-full" data-testid="git-conflict" data-path={filePath}>
      <div className="flex flex-col gap-2 px-4 py-3">
        <div className="text-sm font-medium truncate">{filePath}</div>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="ghost" loading={busyAction === 'resolve-conflict'} onClick={() => resolve('current')} data-testid="git-use-current">
            {conflict.hasCurrent ? 'Use current' : 'Keep deleted (current)'}
          </Button>
          <Button size="sm" variant="ghost" loading={busyAction === 'resolve-conflict'} onClick={() => resolve('incoming')} data-testid="git-use-incoming">
            {conflict.hasIncoming ? 'Use incoming' : 'Keep deleted (incoming)'}
          </Button>
          {!conflict.binary && (
            <Button size="sm" loading={busyAction === 'resolve-conflict'} onClick={() => resolve('content')} data-testid="git-mark-resolved">
              Save edits and mark resolved
            </Button>
          )}
        </div>
        <div className="text-xs opacity-70">
          Current is {labels.current}. Incoming is {labels.incoming}.{' '}
          {conflict.binary ? 'Choose a side for this binary file.' : 'Or edit the file below and remove all conflict markers before saving.'}
        </div>
      </div>
      {!conflict.binary && (
        <div className="flex-1 overflow-hidden" data-testid="git-conflict-editor">
          <CodeEditor
            theme={displayedTheme}
            value={content}
            onEdit={(value) => onEdit(version, value)}
            mode={editorMode(filePath)}
            font={get(preferences, 'font.codeFont', 'default')}
          />
        </div>
      )}
    </div>
  );
};

export default ConflictResolver;
