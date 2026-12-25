// Light, dark, or as the system has it. Each window and browser remembers its
// own choice: what suits a phone in a dark room need not suit the computer.

export type Theme = 'system' | 'light' | 'dark';

const THEME_KEY = 'audiosyncroute.theme';

/** Anything that is no choice means the system's. */
export function parseTheme(text: string | null): Theme {
  return text === 'light' || text === 'dark' ? text : 'system';
}

/** The stylesheet follows the system as long as `data-theme` is not there. */
function apply(theme: Theme): void {
  if (theme === 'system') delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
}

/** Applies the remembered choice and lets `select` change it. */
export function setUpTheme(select: HTMLSelectElement): void {
  let theme: Theme = 'system';
  try {
    theme = parseTheme(localStorage.getItem(THEME_KEY));
  } catch {
    // Storage can be switched off; then the system decides.
  }
  apply(theme);
  select.value = theme;
  select.addEventListener('change', () => {
    const chosen = parseTheme(select.value);
    apply(chosen);
    try {
      localStorage.setItem(THEME_KEY, chosen);
    } catch {
      // Not being able to remember the choice is no reason to fail.
    }
  });
}
