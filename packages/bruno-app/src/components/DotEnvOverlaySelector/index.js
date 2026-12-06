import classnames from 'classnames';
import toast from 'react-hot-toast';
import { IconCaretDown, IconKey } from '@tabler/icons';
import MenuDropdown from 'ui/MenuDropdown';
import StyledWrapper from './StyledWrapper';
import useActiveDotEnvFile from './useActiveDotEnvFile';

// Menu item test ids are `dotenv-overlay-menu-<id>`; a file name never equals this id.
const NONE_ID = 'none';

/**
 * Picks the `.env.<name>` file layered over the collection's `.env` (docs/fork/specs/switchable-dotenv.md).
 * Hidden while the collection has no such file and none is picked.
 */
const DotEnvOverlaySelector = ({ collection }) => {
  const [activeFile, selectFile] = useActiveDotEnvFile(collection.pathname);
  const overlayFiles = (collection.dotEnvFiles || []).map((file) => file.filename).filter((filename) => filename !== '.env');

  if (!overlayFiles.length && !activeFile) {
    return null;
  }

  const select = (filename) => {
    selectFile(filename).catch((err) => toast.error(err?.message || 'Could not switch the .env file'));
  };

  const items = [
    { id: NONE_ID, label: 'None', onClick: () => select(null) },
    ...overlayFiles.map((filename) => ({
      id: filename,
      label: filename,
      onClick: () => select(filename)
    }))
  ];

  return (
    <StyledWrapper>
      <MenuDropdown
        items={items}
        selectedItemId={activeFile || NONE_ID}
        placement="bottom-end"
        data-testid="dotenv-overlay-menu"
      >
        <button
          type="button"
          className={classnames('dotenv-trigger flex items-center gap-1 cursor-pointer', { inactive: !activeFile })}
          aria-label="Select the .env file layered over .env"
          title="Layered over .env"
          data-testid="dotenv-overlay-trigger"
        >
          <IconKey size={14} strokeWidth={1.5} className="icon" />
          <span className="max-w-36 truncate">{activeFile || '.env'}</span>
          <IconCaretDown size={12} strokeWidth={2} className="caret" />
        </button>
      </MenuDropdown>
    </StyledWrapper>
  );
};

export default DotEnvOverlaySelector;
