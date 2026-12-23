import { useState } from 'react';
import { Dialog } from '@datazen/ui';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { useKeyboardShortcuts } from '../useKeyboardShortcuts';

afterEach(cleanup);

function Workspace({ newQuery }: { newQuery: () => void }) {
  const [open, setOpen] = useState(false);
  useKeyboardShortcuts([
    { key: 'Mod+N', scope: 'global', action: newQuery, description: 'New query' },
  ]);
  return (
    <>
      <button type="button" onClick={() => setOpen(true)}>
        Show result
      </button>
      <Dialog open={open} title="Query result" onClose={() => setOpen(false)}>
        Query failed
      </Dialog>
    </>
  );
}

it('keeps workspace shortcuts outside the modal and restores them on dismissal', () => {
  const newQuery = vi.fn();
  render(<Workspace newQuery={newQuery} />);
  const trigger = screen.getByRole('button', { name: 'Show result' });
  trigger.focus();
  fireEvent.click(trigger);

  const close = screen.getByRole('button', { name: 'Close' });
  expect(close).toHaveFocus();
  fireEvent.keyDown(close, { key: 'n', metaKey: true });
  expect(newQuery).not.toHaveBeenCalled();

  fireEvent.keyDown(close, { key: 'Escape' });
  expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  expect(trigger).toHaveFocus();
  fireEvent.keyDown(trigger, { key: 'n', metaKey: true });
  expect(newQuery).toHaveBeenCalledTimes(1);
});
