import toast from 'react-hot-toast';
import useActiveDotEnvFile from 'hooks/useActiveDotEnvFile';
import StyledWrapper from './StyledWrapper';

/**
 * Fork feature: marks the `.env*` file in use in the collection's .env Files list, and lets
 * another file be put in use from there (docs/fork/specs/active-dotenv.md).
 */
const DotEnvFileInUse = ({ collection, filename }) => {
  const [activeFile, selectFile] = useActiveDotEnvFile(collection);

  if (filename === activeFile) {
    return (
      <StyledWrapper>
        <span className="in-use-badge" data-testid="dotenv-file-in-use">In use</span>
      </StyledWrapper>
    );
  }

  const use = (event) => {
    event.stopPropagation();
    selectFile(filename).catch((err) => toast.error(err?.message || 'Could not switch the .env file'));
  };

  return (
    <StyledWrapper>
      <button
        type="button"
        className="use-button"
        onClick={use}
        title={`Use ${filename} for {{process.env.*}} in this collection`}
        data-testid="dotenv-file-use"
      >
        Use
      </button>
    </StyledWrapper>
  );
};

export default DotEnvFileInUse;
