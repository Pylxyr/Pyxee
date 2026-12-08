import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import Select, { type SelectOption } from './Select.svelte';

const OPTIONS: SelectOption[] = [
  { value: 'de', label: 'Germany' },
  { value: 'gone', label: 'Gone', sub: 'Not available', disabled: true },
  { value: 'jp', label: 'Japan' },
  { value: 'us', label: 'United States' },
];

function setup(value = 'jp', options = OPTIONS) {
  const onchange = vi.fn();
  render(Select, { label: 'Country', value, options, onchange });
  const box = screen.getByRole('combobox', { name: 'Country' });
  const active = () => document.getElementById(box.getAttribute('aria-activedescendant') ?? '')?.textContent?.trim();
  return { box, onchange, active };
}

describe('the themed drop-down', () => {
  it('names the choice, opens a list of options with the chosen one marked, and a click picks one', async () => {
    const { box, onchange } = setup();
    expect(box.textContent).toContain('Japan');
    expect(box.getAttribute('aria-expanded')).toBe('false');
    await fireEvent.click(box);
    expect(box.getAttribute('aria-expanded')).toBe('true');
    const list = screen.getByRole('listbox', { name: 'Country' });
    expect(box.getAttribute('aria-controls')).toBe(list.id);
    expect(screen.getByRole('option', { name: 'Japan' }).getAttribute('aria-selected')).toBe('true');
    expect(screen.getByRole('option', { name: /Gone/ }).getAttribute('aria-disabled')).toBe('true');
    await fireEvent.click(screen.getByRole('option', { name: 'United States' }));
    expect(onchange).toHaveBeenCalledWith('us');
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(document.activeElement).toBe(box);
  });

  it('works from the keyboard like a <select>, keeping the focus on the button and skipping what cannot be chosen', async () => {
    const { box, onchange, active } = setup();
    box.focus();
    await fireEvent.keyDown(box, { key: 'ArrowDown' });
    expect(screen.getByRole('listbox')).toBeTruthy();
    expect(active()).toBe('Japan');
    await fireEvent.keyDown(box, { key: 'ArrowUp' });
    expect(active()).toBe('Germany');
    await fireEvent.keyDown(box, { key: 'ArrowDown' });
    expect(active()).toBe('Japan');
    await fireEvent.keyDown(box, { key: 'End' });
    expect(active()).toBe('United States');
    await fireEvent.keyDown(box, { key: 'Home' });
    expect(active()).toBe('Germany');
    await fireEvent.keyDown(box, { key: 'u' });
    expect(active()).toBe('United States');
    expect(document.activeElement).toBe(box);
    await fireEvent.keyDown(box, { key: 'Enter' });
    expect(onchange).toHaveBeenCalledWith('us');
    expect(screen.queryByRole('listbox')).toBeNull();
  });

  it('Escape closes the list without choosing, and does not reach what is behind it (a sheet would close)', async () => {
    const { box, onchange } = setup();
    const behind = vi.fn();
    document.addEventListener('keydown', behind);
    await fireEvent.click(box);
    await fireEvent.keyDown(box, { key: 'ArrowDown' });
    await fireEvent.keyDown(box, { key: 'Escape' });
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(onchange).not.toHaveBeenCalled();
    expect(behind).not.toHaveBeenCalled();
    document.removeEventListener('keydown', behind);
  });

  it('typing a name on the closed button picks that option, as on a <select>', async () => {
    const { box, onchange } = setup();
    await fireEvent.keyDown(box, { key: 'g' });
    expect(onchange).toHaveBeenCalledWith('de');
    expect(screen.queryByRole('listbox')).toBeNull();
  });

  it('a press elsewhere closes the list without choosing', async () => {
    const { box, onchange } = setup();
    await fireEvent.click(box);
    await fireEvent.pointerDown(document.body);
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(onchange).not.toHaveBeenCalled();
  });

  it('a scroll of the page under it (the focus bringing the button into view) leaves the list open', async () => {
    const { box } = setup();
    await fireEvent.click(box);
    await fireEvent.scroll(document.body);
    expect(screen.getByRole('listbox')).toBeTruthy();
  });

  it('when disabled or empty, it does not open and shows its placeholder', async () => {
    const onchange = vi.fn();
    render(Select, { label: 'Empty', value: '', options: [], placeholder: '…', onchange });
    const box = screen.getByRole('combobox', { name: 'Empty' });
    expect(box.textContent).toContain('…');
    await fireEvent.click(box);
    expect(screen.queryByRole('listbox')).toBeNull();
  });
});
