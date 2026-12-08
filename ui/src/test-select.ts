import { fireEvent, within } from '@testing-library/svelte';

/** The option a themed drop-down (`Select.svelte`) shows as chosen, read off its button. */
export function chosen(combobox: HTMLElement): string {
  return combobox.querySelector('.select-value')?.textContent ?? '';
}

/** Opens a themed drop-down and picks the option of that name, as a click would. */
export async function choose(combobox: HTMLElement, option: string | RegExp) {
  await fireEvent.click(combobox);
  const id = combobox.getAttribute('aria-controls');
  const list = id ? document.getElementById(id) : null;
  if (!list) throw new Error(`${combobox.getAttribute('aria-label')} did not open`);
  await fireEvent.click(within(list).getByRole('option', { name: option }));
}

/** The names of a themed drop-down's options (it is opened to read them, then closed). */
export async function optionsOf(combobox: HTMLElement): Promise<HTMLElement[]> {
  await fireEvent.click(combobox);
  const list = document.getElementById(combobox.getAttribute('aria-controls') ?? '');
  const out = list ? within(list).getAllByRole('option') : [];
  await fireEvent.keyDown(combobox, { key: 'Escape' });
  return out;
}

/** An option's name and, after " · ", its second line when it has one ("Speakers · System default"). */
export function labelOf(option: HTMLElement): string {
  const name = option.querySelector('.select-option-label')?.textContent ?? '';
  const sub = option.querySelector('.select-option-sub')?.textContent;
  return sub ? `${name} · ${sub}` : name;
}
