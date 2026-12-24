import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  openRuneWebToolTab,
  parseRuneWebToolOperation,
  runeWebToolTabUrl,
} from '../../../rune-tool-tabs';

afterEach(() => vi.unstubAllGlobals());

describe('Rune Web tool tabs', () => {
  it('accepts only the three stable tool ids', () => {
    expect(parseRuneWebToolOperation('schemaDiff')).toBe('schemaDiff');
    expect(parseRuneWebToolOperation('dataSync')).toBe('dataSync');
    expect(parseRuneWebToolOperation('dataTransfer')).toBe('dataTransfer');
    expect(parseRuneWebToolOperation(null)).toBeNull();
    expect(parseRuneWebToolOperation('connectionId=secret')).toBeNull();
  });

  it('keeps only the Rune UI and tool selectors on the same-origin route', () => {
    const target = new URL(
      runeWebToolTabUrl(
        'https://datazen.example/workspace?ui=react&token=private#editor-state',
        'dataSync',
      ),
    );
    expect(target.origin).toBe('https://datazen.example');
    expect(target.pathname).toBe('/workspace');
    expect([...target.searchParams.entries()]).toEqual([
      ['ui', 'rune'],
      ['tool', 'dataSync'],
    ]);
    expect(target.hash).toBe('');
  });

  it('opens synchronously and severs the child opener', () => {
    const tab = { opener: {} as Window | null };
    const open = vi.fn(() => tab as unknown as Window);
    vi.stubGlobal('window', {
      location: { href: 'https://datazen.example/?query=secret' },
      open,
    });

    expect(openRuneWebToolTab('schemaDiff')).toBe(true);
    expect(open).toHaveBeenCalledWith('https://datazen.example/?ui=rune&tool=schemaDiff', '_blank');
    expect(tab.opener).toBeNull();
  });

  it('leaves the parent untouched when the browser blocks the popup', () => {
    const open = vi.fn(() => null);
    vi.stubGlobal('window', {
      location: { href: 'https://datazen.example/?ui=rune' },
      open,
    });

    expect(openRuneWebToolTab('dataTransfer')).toBe(false);
    expect(open).toHaveBeenCalledTimes(1);
  });
});
