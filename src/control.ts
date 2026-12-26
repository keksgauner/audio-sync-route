// Whether this browser steers: only once it was told to, and only for as long
// as its tab stays open. A picture window starts with what its page had.

const CONTROL_KEY = 'audiosyncroute.control';

export function controlTakenBefore(): boolean {
  try {
    return sessionStorage.getItem(CONTROL_KEY) === 'yes';
  } catch {
    // Storage can be switched off; then control is taken anew.
    return false;
  }
}

export function rememberControl(taken: boolean): void {
  try {
    sessionStorage.setItem(CONTROL_KEY, taken ? 'yes' : 'no');
  } catch {
    // Not being able to remember it is no reason to fail.
  }
}
