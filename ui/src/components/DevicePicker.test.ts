import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { MockBackend } from '$lib/mock';
import { shellSettings } from '$lib/shell.svelte';
import DevicePicker from './DevicePicker.svelte';

let mock: MockBackend;
beforeEach(async () => {
  mock = new MockBackend();
  shellSettings.devices = null;
  shellSettings.error = null;
  await shellSettings.init(mock);
  await shellSettings.loadDevices();
});

const pill = () => screen.findByRole('button', { name: /^Output device: / });

describe("the player bar's output device menu", () => {
  it('opens a menu in the theme with the devices, the chosen one checked, and a choice is saved', async () => {
    render(DevicePicker);
    const button = await pill();
    expect(button.getAttribute('aria-label')).toBe('Output device: Speakers (Realtek Audio)');
    expect(button.getAttribute('aria-expanded')).toBe('false');
    await fireEvent.click(button);
    const menu = within(await screen.findByRole('menu', { name: 'Output device' }));
    const items = menu.getAllByRole('menuitemradio');
    expect(items.map((i) => i.querySelector('.device-item-name')?.textContent)).toEqual(['Follow the system default', 'Speakers (Realtek Audio)', 'Headphones (USB DAC)']);
    expect(items.map((i) => i.getAttribute('aria-checked'))).toEqual(['true', 'false', 'false']);
    // The chosen line has the focus, so the arrows go from there.
    await waitFor(() => expect(document.activeElement).toBe(items[0]));
    await fireEvent.click(menu.getByRole('menuitemradio', { name: /Headphones/ }));
    await waitFor(() => expect(mock.audioDeviceId).toBe('headphones'));
    expect(screen.queryByRole('menu')).toBeNull();
    expect((await pill()).getAttribute('aria-label')).toBe('Output device: Headphones (USB DAC)');
  });

  it('moves with the arrow keys, wraps around, and Escape closes it and gives the focus back', async () => {
    render(DevicePicker);
    await fireEvent.click(await pill());
    const menu = await screen.findByRole('menu', { name: 'Output device' });
    const items = within(menu).getAllByRole('menuitemradio');
    await waitFor(() => expect(document.activeElement).toBe(items[0]));
    await fireEvent.keyDown(menu, { key: 'ArrowUp' });
    expect(document.activeElement).toBe(items.at(-1));
    await fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(items[0]);
    await fireEvent.keyDown(menu, { key: 'End' });
    expect(document.activeElement).toBe(items.at(-1));
    await fireEvent.keyDown(menu, { key: 'Escape' });
    expect(screen.queryByRole('menu')).toBeNull();
    expect(document.activeElement).toBe(await pill());
  });

  it('closes when you press somewhere else', async () => {
    render(DevicePicker);
    await fireEvent.click(await pill());
    await screen.findByRole('menu', { name: 'Output device' });
    await fireEvent.pointerDown(document.body);
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('shows a chosen device that is gone as checked but not choosable', async () => {
    mock.audioDeviceId = 'gone';
    await shellSettings.loadDevices();
    render(DevicePicker);
    await fireEvent.click(await pill());
    const gone = within(await screen.findByRole('menu', { name: 'Output device' })).getByRole('menuitemradio', { name: /Not connected/ });
    expect(gone.getAttribute('aria-checked')).toBe('true');
    expect((gone as HTMLButtonElement).disabled).toBe(true);
  });
});
