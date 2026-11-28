/**
 * @vitest-environment jsdom
 */
import { expect, it } from 'vitest';
import { h, signal } from '../src/engine';

it('drops the previous link when a reactive href turns unsafe', () => {
  const href = signal('https://example.com/');
  const link = h('a', { href: () => href() }, 'go') as HTMLAnchorElement;
  expect(link.getAttribute('href')).toBe('https://example.com/');
  href.set('javascript:alert(1)');
  expect(link.getAttribute('href')).toBeNull();
  href.set('/safe');
  expect(link.getAttribute('href')).toBe('/safe');
});

it('never sets srcdoc from props', () => {
  const frame = h('iframe', { srcdoc: '<script>alert(1)</script>' }) as HTMLIFrameElement;
  expect(frame.hasAttribute('srcdoc')).toBe(false);
});
