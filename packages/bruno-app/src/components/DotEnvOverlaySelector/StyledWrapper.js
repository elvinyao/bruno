import styled from 'styled-components';

const StyledWrapper = styled.div`
  .dotenv-trigger {
    height: 24px;
    padding: 0.25rem 0.3rem 0.25rem 0.5rem;
    line-height: 1rem;
    border-radius: ${(props) => props.theme.border.radius.base};
    border: 1px solid ${(props) => props.theme.app.collection.toolbar.environmentSelector.border};
    background-color: ${(props) => props.theme.app.collection.toolbar.environmentSelector.bg};
    color: ${(props) => props.theme.app.collection.toolbar.environmentSelector.text};
    user-select: none;

    &:hover {
      border-color: ${(props) => props.theme.app.collection.toolbar.environmentSelector.hoverBorder};
      background-color: ${(props) => props.theme.app.collection.toolbar.environmentSelector.hoverBg};
    }

    &.inactive {
      color: ${(props) => props.theme.colors.text.muted};
    }

    .icon,
    .caret {
      color: ${(props) => props.theme.app.collection.toolbar.environmentSelector.caret};
    }
  }
`;

export default StyledWrapper;
