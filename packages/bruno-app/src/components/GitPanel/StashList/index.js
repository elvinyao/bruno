import React, { useState } from 'react';
import { IconArchive, IconArrowUpRight, IconCheck, IconTrash } from '@tabler/icons';
import ActionIcon from 'ui/ActionIcon';
import Button from 'ui/Button';
import TextInput from 'ui/TextInput';
import ConfirmModal from 'components/MockServer/MockConfirmModal';
import StyledWrapper from './StyledWrapper';

const StashList = ({ stashes, hasChanges, scoped, stagedOutsideScope, busyAction, onStash, run }) => {
  const [message, setMessage] = useState('');
  const [stashToDrop, setStashToDrop] = useState(null);

  const stash = async () => {
    const { ok } = await onStash(message);
    if (ok) setMessage('');
  };

  return (
    <StyledWrapper className="p-3 flex flex-col gap-2" data-testid="git-stashes">
      <div className="text-xs font-semibold uppercase opacity-70">Repository stashes</div>
      {scoped && (
        <div className="text-xs opacity-70">
          {stagedOutsideScope > 0
            ? 'Unstage changes outside this folder to stash here.'
            : 'Stash saves this folder. Apply and Pop affect the whole repository.'}
        </div>
      )}
      <div className="flex gap-2">
        <TextInput
          className="flex-1"
          size="sm"
          placeholder="Stash message (optional)"
          value={message}
          onChange={(event) => setMessage(event.target.value)}
          data-testid="git-stash-message"
        />
        <Button size="sm" variant="ghost" icon={<IconArchive size={14} />} disabled={!hasChanges || stagedOutsideScope > 0} loading={busyAction === 'stash-push'} onClick={stash} data-testid="git-stash-push">
          Stash
        </Button>
      </div>
      {stashes.map((entry) => (
        <div key={entry.hash || entry.index} className="flex items-center gap-1 text-sm" data-testid="git-stash-item">
          <span className="flex-1 truncate" title={entry.message}>{entry.message}</span>
          <ActionIcon size="sm" label="Apply (keep stash)" onClick={() => run('stash-apply', { index: entry.index, hash: entry.hash }, { successMessage: 'Stash applied' })} data-testid="git-stash-apply">
            <IconCheck size={14} strokeWidth={1.5} />
          </ActionIcon>
          <ActionIcon size="sm" label="Pop (apply and remove)" onClick={() => run('stash-pop', { index: entry.index, hash: entry.hash }, { successMessage: 'Stash popped' })} data-testid="git-stash-pop">
            <IconArrowUpRight size={14} strokeWidth={1.5} />
          </ActionIcon>
          <ActionIcon size="sm" label="Drop" onClick={() => setStashToDrop(entry)} data-testid="git-stash-drop">
            <IconTrash size={14} strokeWidth={1.5} />
          </ActionIcon>
        </div>
      ))}
      {stashToDrop && (
        <ConfirmModal
          title="Drop stash?"
          confirmText="Drop"
          confirmButtonColor="danger"
          dataTestId="git-stash-drop-confirm"
          onClose={() => setStashToDrop(null)}
          onConfirm={() => {
            const { index, hash } = stashToDrop;
            setStashToDrop(null);
            run('stash-drop', { index, hash });
          }}
        >
          “{stashToDrop.message}” is deleted for good.
        </ConfirmModal>
      )}
    </StyledWrapper>
  );
};

export default StashList;
