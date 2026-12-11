import styled from 'styled-components';

const StyledWrapper = styled.span`
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;

  .in-use-badge {
    font-size: 11px;
    line-height: 1rem;
    padding: 0 6px;
    border-radius: ${(props) => props.theme.border.radius.sm};
    color: ${(props) => props.theme.status.success.text};
    background-color: ${(props) => props.theme.status.success.background};
  }

  .use-button {
    font-size: 11px;
    line-height: 1rem;
    padding: 0 6px;
    border-radius: ${(props) => props.theme.border.radius.sm};
    color: ${(props) => props.theme.colors.text.muted};
    border: 1px solid transparent;
    visibility: hidden;

    &:hover {
      color: ${(props) => props.theme.text};
      border-color: ${(props) => props.theme.app.collection.toolbar.environmentSelector.border};
    }
  }

  .environment-item:hover & .use-button,
  .use-button:focus-visible {
    visibility: visible;
  }
`;

export default StyledWrapper;
