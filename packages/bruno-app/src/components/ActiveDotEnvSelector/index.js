import classnames from 'classnames';
import toast from 'react-hot-toast';
import { useDispatch } from 'react-redux';
import { IconAlertTriangle, IconCaretDown, IconCheck, IconKey, IconSettings } from '@tabler/icons';
import MenuDropdown from 'ui/MenuDropdown';
import { addTab } from 'providers/ReduxStore/slices/tabs';
import useActiveDotEnvFile, { getActiveDotEnvState } from 'hooks/useActiveDotEnvFile';
import StyledWrapper from './StyledWrapper';

const MANAGE_ID = 'manage-dotenv-files';

const TITLES = {
  ok: (file) => `${file} is in use for {{process.env.*}} in this collection`,
  none: () => 'This collection has no .env file',
  missing: (file) => `${file} is selected but no longer exists: requests get no .env variables`
};

/**
 * Fork feature: picks the collection's `.env*` file in use (docs/fork/specs/active-dotenv.md).
 * Always shown, left of the environment selector, so the account a request will use is visible.
 */
const ActiveDotEnvSelector = ({ collection }) => {
  const dispatch = useDispatch();
  const [activeFile, selectFile] = useActiveDotEnvFile(collection);
  const dotEnvFiles = collection.dotEnvFiles || [];
  const state = getActiveDotEnvState(activeFile, dotEnvFiles);

  const filenames = dotEnvFiles.map((file) => file.filename);
  if (state === 'missing') {
    filenames.push(activeFile);
  }

  const select = (filename) => {
    if (filename === activeFile) return;
    selectFile(filename).catch((err) => toast.error(err?.message || 'Could not switch the .env file'));
  };

  const openEnvironmentSettings = () => {
    dispatch(
      addTab({
        uid: `${collection.uid}-environment-settings`,
        collectionUid: collection.uid,
        type: 'environment-settings'
      })
    );
  };

  const fileItems = filenames.length
    ? filenames.map((filename) => {
        const missing = state === 'missing' && filename === activeFile;
        return {
          id: filename,
          label: missing ? `${filename} (missing)` : filename,
          onClick: () => select(filename),
          rightSection: filename === activeFile ? <IconCheck size={14} strokeWidth={1.5} /> : null
        };
      })
    : [{ id: 'no-dotenv-files', type: 'label', label: 'No .env files yet' }];

  const items = [
    { id: 'active-dotenv-label', type: 'label', label: '.env file in use' },
    ...fileItems,
    { id: 'active-dotenv-divider', type: 'divider' },
    {
      id: MANAGE_ID,
      label: 'Manage .env files',
      leftSection: <IconSettings size={14} strokeWidth={1.5} />,
      onClick: openEnvironmentSettings
    }
  ];

  const Icon = state === 'missing' ? IconAlertTriangle : IconKey;

  return (
    <StyledWrapper>
      <MenuDropdown items={items} selectedItemId={activeFile} placement="bottom-end" data-testid="active-dotenv-menu">
        <button
          type="button"
          className={classnames('dotenv-trigger flex items-center gap-1 cursor-pointer', `state-${state}`)}
          aria-label="Select the .env file in use"
          title={TITLES[state](activeFile)}
          data-testid="active-dotenv-trigger"
          data-state={state}
        >
          <Icon size={14} strokeWidth={1.5} className="icon" />
          <span className="max-w-36 truncate">{activeFile}</span>
          <IconCaretDown size={12} strokeWidth={2} className="caret" />
        </button>
      </MenuDropdown>
    </StyledWrapper>
  );
};

export default ActiveDotEnvSelector;
