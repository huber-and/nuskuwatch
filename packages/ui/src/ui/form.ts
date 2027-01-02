/*
 * Copyright 2026 Andreas Huber
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 * @author Andreas Huber
 */

import { t } from '../core/i18n';
import { element, labelled } from './dom';
import { Modal } from './modal';

type Control = HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;

/** Addresses and queries have to stay as they were typed. A tablet would correct them. */
function literal(control: HTMLInputElement | HTMLTextAreaElement): void {
  control.spellcheck = false;
  control.autocapitalize = 'off';
  control.setAttribute('autocorrect', 'off');
}

/** Labelled fields, read by their names. */
export class Fields {
  readonly node = element('div', 'fields');
  private readonly controls = new Map<string, Control>();
  /** What was there before the user came. */
  private readonly start = new Map<string, string | boolean>();
  private lists = 0;

  private add<T extends Control>(name: string, label: string, control: T, hint = ''): T {
    control.name = name;
    this.controls.set(name, control);
    this.start.set(name, this.content(name));
    const row = labelled(label, control);
    if (hint) row.append(element('small', '', hint));
    this.node.append(row);
    return control;
  }

  text(name: string, label: string, value: string, options: { hint?: string; placeholder?: string; required?: boolean; type?: 'text' | 'password' | 'url' } = {}): HTMLInputElement {
    const input = element('input');
    input.type = options.type ?? 'text';
    input.value = value;
    input.placeholder = options.placeholder ?? '';
    input.required = options.required ?? false;
    literal(input);
    input.autocomplete = 'off';
    return this.add(name, label, input, options.hint);
  }

  number(name: string, label: string, value: number | undefined, min: number, max: number, options: { hint?: string; optional?: boolean; placeholder?: string } = {}): HTMLInputElement {
    const input = element('input');
    input.type = 'number';
    input.min = String(min);
    input.max = String(max);
    input.required = !options.optional;
    input.placeholder = options.placeholder ?? '';
    input.value = value === undefined ? '' : String(value);
    return this.add(name, label, input, options.hint);
  }

  tick(name: string, label: string, value: boolean, hint = ''): HTMLInputElement {
    const input = element('input');
    input.type = 'checkbox';
    input.checked = value;
    return this.add(name, label, input, hint);
  }

  choice(name: string, label: string, value: string, choices: Readonly<Record<string, string>>): HTMLSelectElement {
    const select = element('select');
    for (const [key, text] of Object.entries(choices)) select.add(new Option(text, key));
    select.value = value;
    return this.add(name, label, select);
  }

  area(name: string, label: string, value: string, hint = ''): HTMLTextAreaElement {
    const area = element('textarea');
    area.rows = 2;
    area.value = value;
    literal(area);
    return this.add(name, label, area, hint);
  }

  /** Suggestions for a text field. Anything else can still be typed. */
  suggest(name: string, values: readonly string[]): void {
    const input = this.controls.get(name) as HTMLInputElement;
    let list = input.list;
    if (!list) {
      list = element('datalist');
      list.id = `list-${name}-${++this.lists}`;
      this.node.append(list);
      input.setAttribute('list', list.id);
    }
    list.replaceChildren(...values.map((value) => new Option(value, value)));
  }

  /** Hides a field, which also takes it out of the validation. */
  show(name: string, visible: boolean): void {
    const control = this.controls.get(name)!;
    control.disabled = !visible;
    control.closest('label')!.hidden = !visible;
  }

  value(name: string): string {
    return this.controls.get(name)!.value.trim();
  }

  /** Spaces may belong to it. */
  secret(name: string): string {
    return this.controls.get(name)!.value;
  }

  numberOf(name: string): number | undefined {
    const value = (this.controls.get(name) as HTMLInputElement).valueAsNumber;
    return Number.isNaN(value) ? undefined : value;
  }

  private content(name: string): string | boolean {
    const control = this.controls.get(name)!;
    return control instanceof HTMLInputElement && control.type === 'checkbox' ? control.checked : control.value;
  }

  /** Whether the user has changed a field, or any of them. */
  changed(name?: string): boolean {
    const names = name === undefined ? [...this.controls.keys()] : [name];
    return names.some((it) => this.controls.has(it) && this.content(it) !== this.start.get(it));
  }

  /** Something else has switched it. That is no change by the user. */
  tickFrom(name: string, value: boolean): void {
    (this.controls.get(name) as HTMLInputElement).checked = value;
    this.start.set(name, value);
  }

  ticked(name: string): boolean {
    return (this.controls.get(name) as HTMLInputElement).checked;
  }
}

/** A dialog that stays open until `submit` has worked, and shows why it did not. Resolves to whether it did. */
export async function formDialog(
  title: string,
  body: readonly HTMLElement[],
  submit: () => Promise<void>,
  extra?: { readonly text: string; readonly run: (show: (node: HTMLElement) => void) => Promise<void> },
): Promise<boolean> {
  const modal = new Modal('form-dialog');
  const result = element('div', 'result');
  result.setAttribute('role', 'status');
  const show = (node: HTMLElement) => result.replaceChildren(node);
  const guarded = async (action: () => Promise<void>, button: HTMLButtonElement) => {
    button.disabled = true;
    try {
      await action();
    } catch (error) {
      show(element('p', 'error', error instanceof Error ? error.message : String(error)));
    } finally {
      button.disabled = false;
    }
  };
  const save = modal.submit(t('Sichern', 'Save'));
  const more: HTMLButtonElement[] = [];
  if (extra) {
    const button = modal.button(extra.text, () => {
      if (modal.form.reportValidity()) void guarded(() => extra.run(show), button);
    });
    more.push(button);
  }
  modal.form.addEventListener('submit', (event) => {
    event.preventDefault();
    void guarded(async () => {
      await submit();
      modal.dialog.close('ok');
    }, save);
  });
  const content = element('div', 'form-body');
  content.append(...body);
  return modal.show(title, [content, result, modal.actions(...more, 'space', modal.cancel(), save)], { result: (value) => value === 'ok' });
}
