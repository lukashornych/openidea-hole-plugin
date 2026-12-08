/**
 * Selection history of tabs, most recently selected last. When a tab closes, the previously selected one is
 * selected again instead of a neighbour.
 */
export class TabHistory<T> {
  private order: T[] = [];

  /** Records that `tab` was selected. */
  selected(tab: T): void {
    this.order = this.order.filter((t) => t !== tab);
    this.order.push(tab);
  }

  /** Forgets a closed tab. */
  remove(tab: T): void {
    this.order = this.order.filter((t) => t !== tab);
  }

  /** The most recently selected tab other than `tab`, or undefined. */
  previous(tab: T): T | undefined {
    for (let i = this.order.length - 1; i >= 0; i--) {
      if (this.order[i] !== tab) return this.order[i];
    }
    return undefined;
  }

  asList(): T[] {
    return [...this.order];
  }
}
