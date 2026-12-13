import React, { useState } from 'react';
import { IconTrash, IconCheck } from '@tabler/icons';
import toast from 'react-hot-toast';
import Modal from 'components/Modal';
import Portal from 'components/Portal';
import ActionIcon from 'ui/ActionIcon';
import Button from 'ui/Button';
import Select from 'ui/Select';
import TextInput from 'ui/TextInput';
import useGitQuery from '../useGitQuery';
import ConfirmModal from 'components/MockServer/MockConfirmModal';

const BranchesModal = ({ targetPath, status, busyAction, run, confirmDrafts, onClose }) => {
  const { data: branches, error: loadError, reload: loadBranches } = useGitQuery('branches', { targetPath }, 'Could not list branches');
  const [newBranchName, setNewBranchName] = useState('');
  const [pendingSwitch, setPendingSwitch] = useState(null);
  const [branchToDelete, setBranchToDelete] = useState(null);

  const [trackingBranch, setTrackingBranch] = useState(null);
  const choosingExisting = trackingBranch?.matches.length > 0;
  const localNameTaken = trackingBranch && !choosingExisting && branches.local.some((branch) => branch.name === trackingBranch.localName.trim());

  const switchBranch = async ({ action, name, stashFirst, remote, localName }) => {
    if (stashFirst) {
      const stashed = await run('stash-push', { repoWide: true, message: `Before switching to ${name}` });
      if (!stashed.ok) return;
    }
    const result = await run(action, { name, remote, localName }, { successMessage: `Switched to ${localName || name}` });
    if (result.ok) {
      onClose();
    } else if (stashFirst) {
      toast.error(`Your changes are saved in the stash "Before switching to ${name}". Pop it to get them back.`);
    }
  };

  // Checkout rewrites files across the whole repo, so uncommitted work anywhere in it is offered a stash first.
  const requestSwitch = (action, name, remote = false, localName) =>
    confirmDrafts(action === 'create-branch' ? 'Creating a branch' : 'Switching branches', () => {
      if (status.repoHasTrackedChanges) {
        setPendingSwitch({ action, name, remote, localName });
      } else {
        switchBranch({ action, name, remote, localName, stashFirst: false });
      }
    });

  const checkoutRemote = (name) => {
    const matches = branches.local.filter((branch) => branch.upstreamRef === `refs/remotes/${name}`).map((branch) => branch.name);
    if (matches.length === 1) {
      requestSwitch('checkout', name, true, matches[0]);
      return;
    }
    const localName = name.slice(name.indexOf('/') + 1);
    if (matches.length > 1 || branches.local.some((branch) => branch.name === localName)) {
      setTrackingBranch({ name, localName: '', matches });
      return;
    }
    requestSwitch('checkout', name, true, localName);
  };

  const deleteBranch = async (name, force) => {
    const result = await run('delete-branch', { name, force }, { successMessage: `Deleted ${name}` });
    if (!result.ok && !force && /not fully merged/i.test(result.error)) {
      setBranchToDelete({ name, needsForce: true });
      return;
    }
    loadBranches();
  };

  return (
    <Portal>
      <Modal size="md" title="Branches" hideFooter handleCancel={onClose} dataTestId="git-branches-modal">
        <div className="flex flex-col gap-4">
          <div className="flex gap-2 items-end">
            <TextInput
              className="flex-1"
              label="New branch from the current HEAD"
              placeholder="feature/my-change"
              value={newBranchName}
              onChange={(event) => setNewBranchName(event.target.value)}
              data-testid="git-new-branch-name"
            />
            <Button
              disabled={!newBranchName.trim()}
              loading={busyAction === 'create-branch'}
              onClick={() => requestSwitch('create-branch', newBranchName.trim())}
              data-testid="git-create-branch-confirm"
            >
              Create and switch
            </Button>
          </div>

          {loadError && <div className="text-sm" data-testid="git-branches-error">{loadError}</div>}
          {branches && (
            <>
              <div className="text-xs font-semibold uppercase opacity-70">Local</div>
              {branches.local.map((branch) => (
                <div key={branch.name} className="flex items-center gap-2 text-sm" data-testid="git-branch-item" data-branch={branch.name}>
                  <span className="w-4">{branch.name === branches.current && <IconCheck size={14} />}</span>
                  <span className="flex-1 truncate">{branch.name}</span>
                  {branch.upstream && (
                    <span className="text-xs opacity-70">
                      {branch.upstream} ↑{branch.ahead} ↓{branch.behind}
                    </span>
                  )}
                  {branch.name !== branches.current && (
                    <>
                      <Button size="sm" variant="ghost" onClick={() => requestSwitch('checkout', branch.name)} data-testid="git-branch-switch">
                        Switch
                      </Button>
                      <ActionIcon size="sm" label="Delete branch" onClick={() => setBranchToDelete({ name: branch.name, needsForce: false })} data-testid="git-branch-delete">
                        <IconTrash size={14} strokeWidth={1.5} />
                      </ActionIcon>
                    </>
                  )}
                </div>
              ))}
              {branches.remote.length > 0 && <div className="text-xs font-semibold uppercase opacity-70">Remote</div>}
              {branches.remote.map((name) => (
                <div key={name} className="flex items-center gap-2 text-sm" data-testid="git-remote-branch-item" data-branch={name}>
                  <span className="w-4" />
                  <span className="flex-1 truncate">{name}</span>
                  <Button size="sm" variant="ghost" onClick={() => checkoutRemote(name)} data-testid="git-branch-switch">
                    Check out
                  </Button>
                </div>
              ))}
            </>
          )}
        </div>
      </Modal>

      {trackingBranch && (
        <ConfirmModal
          title={`Check out ${trackingBranch.name}`}
          confirmText={choosingExisting ? 'Switch' : 'Create and switch'}
          confirmDisabled={!trackingBranch.localName.trim() || localNameTaken}
          dataTestId="git-track-remote"
          onClose={() => setTrackingBranch(null)}
          onConfirm={() => {
            setTrackingBranch(null);
            requestSwitch('checkout', trackingBranch.name, true, trackingBranch.localName.trim());
          }}
        >
          {choosingExisting ? (
            <Select
              label="Choose a local branch tracking this remote branch"
              data={trackingBranch.matches}
              value={trackingBranch.localName}
              allowDeselect={false}
              onChange={(localName) => setTrackingBranch({ ...trackingBranch, localName })}
              data-testid="git-tracking-branch-select"
            />
          ) : (
            <TextInput
              label="Local branch name already in use. Choose a new name."
              value={trackingBranch.localName}
              onChange={(event) => setTrackingBranch({ ...trackingBranch, localName: event.target.value })}
              data-testid="git-tracking-branch-name"
            />
          )}
        </ConfirmModal>
      )}

      {pendingSwitch && (
        <ConfirmModal
          title="You have uncommitted changes"
          confirmText="Stash and switch"
          confirmButtonColor="primary"
          dataTestId="git-stash-and-switch"
          onClose={() => setPendingSwitch(null)}
          onConfirm={() => {
            const next = pendingSwitch;
            setPendingSwitch(null);
            switchBranch({ ...next, stashFirst: true });
          }}
          footerLeft={(
            <Button
              variant="ghost"
              color="secondary"
              onClick={() => {
                const next = pendingSwitch;
                setPendingSwitch(null);
                switchBranch({ ...next, stashFirst: false });
              }}
              data-testid="git-switch-anyway"
            >
              Switch anyway
            </Button>
          )}
        >
          Stash them first so they can be popped back later? Switching anyway carries them over, or fails if they clash
          with {pendingSwitch.name}.
        </ConfirmModal>
      )}

      {branchToDelete && (
        <ConfirmModal
          title={branchToDelete.needsForce ? `${branchToDelete.name} is not merged` : `Delete ${branchToDelete.name}?`}
          confirmText={branchToDelete.needsForce ? 'Delete anyway' : 'Delete'}
          confirmButtonColor="danger"
          dataTestId="git-branch-delete-confirm"
          onClose={() => setBranchToDelete(null)}
          onConfirm={() => {
            const { name, needsForce } = branchToDelete;
            setBranchToDelete(null);
            deleteBranch(name, needsForce);
          }}
        >
          {branchToDelete.needsForce
            ? 'Its commits are not on any other branch. Deleting it may lose them.'
            : 'The local branch is deleted. The remote branch, if any, stays.'}
        </ConfirmModal>
      )}
    </Portal>
  );
};

export default BranchesModal;
