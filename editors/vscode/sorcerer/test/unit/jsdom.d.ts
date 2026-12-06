// The part of jsdom the page script's test uses. jsdom's own types (@types/jsdom) bring the
// browser's DOM types into the whole program, where the extension's code (which runs in Node,
// never in a page) must not see them; so the test types what it touches here.
declare module 'jsdom' {
  export interface PageElement {
    value: string;
    selectedIndex: number;
    selectionStart: number | null;
    selectionEnd: number | null;
    dataset: Record<string, string | undefined>;
    checked: boolean;
    textContent: string | null;
    className: string;
    title: string;
    children: ArrayLike<PageElement>;
    options: ArrayLike<PageElement> & Iterable<PageElement>;
    hasAttribute(name: string): boolean;
    getAttribute(name: string): string | null;
    closest(selectors: string): PageElement | null;
    querySelector(selectors: string): PageElement | null;
    querySelectorAll(selectors: string): ArrayLike<PageElement> & Iterable<PageElement>;
    focus(): void;
    blur(): void;
    click(): void;
    setSelectionRange(start: number, end: number): void;
    dispatchEvent(event: unknown): boolean;
  }

  export interface PageWindow {
    document: {
      activeElement: PageElement | null;
      querySelector(selectors: string): PageElement | null;
      querySelectorAll(selectors: string): ArrayLike<PageElement> & Iterable<PageElement>;
    };
    Event: new (type: string, init?: { bubbles?: boolean }) => unknown;
    KeyboardEvent: new (type: string, init?: { key?: string; bubbles?: boolean; isComposing?: boolean }) => unknown;
    MessageEvent: new (type: string, init?: { data?: unknown }) => unknown;
    dispatchEvent(event: unknown): boolean;
    eval(script: string): unknown;
    getComputedStyle(element: PageElement): { borderTopWidth: string; marginTop: string; paddingTop: string; minWidth: string };
  }

  export class JSDOM {
    constructor(html: string, options?: { runScripts?: 'outside-only' | 'dangerously' });
    readonly window: PageWindow;
  }
}
