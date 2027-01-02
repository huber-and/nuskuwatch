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
import { STATE_LABELS } from '../core/states';
import { call, type Check, type Config, type Entry, type KubeTools } from '../platform/backend';
import { element } from '../ui/dom';
import { Fields, formDialog } from '../ui/form';
import { lamp } from '../ui/lamp';
import { symbolChoice } from '../ui/symbol';
import { formatLabels, formatLog, KIND_LABELS, lines, parseLabels, parseLog } from './checks';

/** The fields of one kind of check. */
interface CheckForm {
  readonly nodes: readonly HTMLElement[];
  read(): Check;
  /** A secret that was entered. */
  secret?(): string;
}

/** The dashboard of a system, or of an entry without one. */
export function dashboardField(fields: Fields, dashboard = ''): void {
  fields.text('dashboard', t('Grafana-Dashboard', 'Grafana dashboard'), dashboard, {
    type: 'url', placeholder: 'https://…/d/…',
    hint: t('Adresse aus dem Browser. Die Diagramme lassen sich dann bei diesem System öffnen.', 'The address from the browser. The charts can then be opened at this system.'),
  });
}

/** `save` gets the entry and a secret if one was entered. It throws to keep the dialog open. `current` is asked again, as the configuration may change meanwhile. */
export function editEntry(entry: Entry, current: () => Config, hasSecret: boolean, save: (entry: Entry, secret: string | undefined) => Promise<void>): Promise<boolean> {
  const config = current();
  const general = new Fields();
  general.text('name', t('Name', 'Name'), entry.name, { required: true });
  general.text('group', t('Gruppe', 'Group'), entry.group, { placeholder: t('z. B. Prod', 'e.g. Prod') });
  general.suggest('group', [...new Set(config.entries.map((other) => other.group).filter(Boolean))]);
  general.text('system', 'System', entry.system ?? '', {
    placeholder: t('z. B. Keycloak', 'e.g. Keycloak'),
    hint: t('Prüfungen mit demselben System werden zusammen angezeigt.', 'Checks with the same system are shown together.'),
  });
  general.suggest('system', [...new Set(config.entries.map((other) => other.system ?? '').filter(Boolean))]);

  const symbol = symbolChoice(entry.symbol, entry.check.type);
  // A system has a symbol of its own.
  const showSymbol = () => (symbol.node.hidden = Boolean(general.value('system')));
  general.node.addEventListener('input', showSymbol);
  showSymbol();
  const form = checkForm(entry.check, config, hasSecret);

  const more = new Fields();
  more.number('interval', t('Intervall in Sekunden', 'Interval in seconds'), entry.interval, 10, 86400, { optional: true, placeholder: String(config.settings.interval) });
  more.text('link', t('Link beim Anklicken', 'Link on click'), entry.link, { type: 'url', placeholder: 'https://' });
  dashboardField(more, entry.dashboard);
  more.text('log', 'Log', formatLog(entry.log), {
    hint: t('Zeigt NabuEdit: ein Pfad oder Kontext/Namespace/deployment/Name', 'Shown in NabuEdit: a path or context/namespace/deployment/name'),
  });
  more.tick('paused', t('Pausiert', 'Paused'), entry.paused);
  const details = element('details');
  details.open = Boolean(entry.interval || entry.link || entry.dashboard || entry.log || entry.paused);
  details.append(element('summary', '', t('Weitere Angaben', 'More')), more.node);

  const read = (): Entry => {
    const interval = more.numberOf('interval');
    const log = parseLog(more.value('log'));
    const chosen = symbol.value();
    const system = general.value('system');
    const dashboard = more.value('dashboard');
    return {
      id: entry.id,
      name: general.value('name'),
      group: general.value('group'),
      paused: more.ticked('paused'),
      link: more.value('link'),
      check: form.read(),
      ...(interval === undefined ? {} : { interval }),
      ...(dashboard ? { dashboard } : {}),
      ...(log ? { log } : {}),
      ...(system ? { system } : {}),
      ...(chosen ? { symbol: chosen } : {}),
    };
  };
  const secret = () => form.secret?.() || undefined;
  return formDialog(KIND_LABELS[entry.check.type], [general.node, ...form.nodes, symbol.node, details], () => save(read(), secret()), {
    text: t('Testen', 'Test'),
    run: async (show) => {
      show(element('p', '', t('Wird geprüft …', 'Checking …')));
      const outcome = await call('try_entry', { entry: read(), config: current(), secret: secret() ?? null });
      const line = element('p', 'outcome');
      const latency = outcome.latencyMs === null ? '' : ` (${outcome.latencyMs} ms)`;
      line.append(lamp(outcome.state), element('span', '', `${STATE_LABELS[outcome.state]}: ${outcome.message}${latency}`));
      show(line);
    },
  });
}

function checkForm(check: Check, config: Config, hasSecret: boolean): CheckForm {
  switch (check.type) {
    case 'http':
      return httpForm(check, hasSecret);
    case 'workloads':
      return workloadsForm(check, config.settings);
    case 'grafana':
      return grafanaForm(check, config);
    case 'loki':
      return lokiForm(check, config);
    default:
      return hostForm(check);
  }
}

function httpForm(check: Extract<Check, { type: 'http' }>, hasSecret: boolean): CheckForm {
  const fields = new Fields();
  fields.text('url', t('Adresse', 'Address'), check.url, { required: true, type: 'url' });
  fields.tick('off', t('Absichtlich abgeschaltet', 'Turned off on purpose'), check.off ?? false, t('Dann ist es eine Störung, wenn der Server antwortet.', 'Then it is a problem if the server answers.'));
  fields.choice('head', t('Methode', 'Method'), check.head ? 'head' : 'get', { get: 'GET', head: 'HEAD' });
  fields.text('status', t('Erwarteter Status', 'Expected status'), check.status, { placeholder: '200-299' });
  fields.text('contains', t('Enthält den Text', 'Contains the text'), check.contains);
  fields.text('jsonPath', t('JSON-Pfad', 'JSON path'), check.jsonPath, { placeholder: 'status' });
  fields.text('jsonValue', t('hat den Wert', 'has the value'), check.jsonValue, { placeholder: 'UP' });
  fields.number('slowMs', t('Warnung ab Millisekunden', 'Warning from milliseconds'), check.slowMs || undefined, 1, 60000, { optional: true, placeholder: t('nie', 'never') });
  fields.choice('auth', t('Anmeldung', 'Sign-in'), check.auth, { none: t('Keine', 'None'), bearer: 'Bearer-Token', basic: t('Name und Passwort', 'Name and password') });
  fields.text('user', t('Benutzer', 'User'), check.user);
  fields.text('secret', t('Token oder Passwort', 'Token or password'), '', secretOptions(hasSecret));
  const update = () => {
    const auth = fields.value('auth');
    fields.show('user', auth === 'basic');
    fields.show('secret', auth !== 'none');
    const off = fields.ticked('off');
    const body = fields.value('head') === 'get' && !off;
    for (const name of ['contains', 'jsonPath', 'jsonValue']) fields.show(name, body);
    for (const name of ['status', 'slowMs']) fields.show(name, !off);
  };
  fields.node.addEventListener('change', update);
  update();
  return {
    nodes: [fields.node],
    read: () => ({
      type: 'http',
      url: fields.value('url'),
      head: fields.value('head') === 'head',
      status: fields.value('status'),
      contains: fields.value('contains'),
      jsonPath: fields.value('jsonPath'),
      jsonValue: fields.value('jsonValue'),
      slowMs: fields.numberOf('slowMs') ?? 0,
      auth: fields.value('auth') as 'none' | 'bearer' | 'basic',
      user: fields.value('user'),
      ...(fields.ticked('off') ? { off: true } : {}),
    }),
    secret: () => (fields.value('auth') === 'none' ? '' : fields.secret('secret')),
  };
}

export function secretOptions(hasSecret: boolean): { type: 'password'; placeholder: string; hint: string } {
  return {
    type: 'password',
    placeholder: hasSecret ? t('unverändert', 'unchanged') : '',
    hint: t('Liegt im Schlüsselbund des Systems. Bei einem anderen Server neu eingeben.', 'Kept in the keychain of the system. Enter it again for another server.'),
  };
}

function hostForm(check: Extract<Check, { type: 'tcp' | 'tls' | 'ping' }>): CheckForm {
  const fields = new Fields();
  fields.text('host', t('Rechner', 'Host'), check.host, { required: true, placeholder: 'db.example.com' });
  if (check.type !== 'ping') fields.number('port', 'Port', check.port, 1, 65535);
  if (check.type === 'tls') fields.number('warnDays', t('Warnung ab Tagen vor dem Ablauf', 'Warning from days before the end'), check.warnDays, 0, 365);
  return {
    nodes: [fields.node],
    read: () => {
      const host = fields.value('host');
      if (check.type === 'ping') return { type: 'ping', host };
      const port = fields.numberOf('port') ?? 0;
      return check.type === 'tcp' ? { type: 'tcp', host, port } : { type: 'tls', host, port, warnDays: fields.numberOf('warnDays') ?? 0 };
    },
  };
}

function workloadsForm(check: Extract<Check, { type: 'workloads' }>, { kubectl, kubeconfig }: KubeTools): CheckForm {
  const tools = { kubectl, kubeconfig };
  const fields = new Fields();
  const context = fields.text('context', t('Kontext', 'Context'), check.context, { required: true });
  const namespace = fields.text('namespace', 'Namespace', check.namespace, { required: true });
  const chosen = new Set(check.names);
  const problem = element('p', 'error');
  problem.hidden = true;
  const list = element('div', 'choices');
  const hint = element('small', '', t('Ohne Auswahl werden alle Workloads des Namespace überwacht.', 'Without a choice, all workloads of the namespace are watched.'));
  const load = element('button', '', t('Workloads auswählen …', 'Choose workloads …'));
  load.type = 'button';

  const attempt = async (action: () => Promise<void>) => {
    problem.hidden = true;
    try {
      await action();
    } catch (error) {
      problem.textContent = String(error);
      problem.hidden = false;
    }
  };
  const draw = (names: readonly string[]) => list.replaceChildren(...names.map((name) => {
    const label = element('label');
    const box = element('input');
    box.type = 'checkbox';
    box.checked = chosen.has(name);
    box.addEventListener('change', () => (box.checked ? chosen.add(name) : chosen.delete(name)));
    label.append(box, name);
    return label;
  }));
  draw(check.names);

  const namespaces = new Map<string, string>();
  const loadNamespaces = () => attempt(async () => {
    const name = context.value.trim();
    if (!name) return;
    const found = await call('kube_namespaces', { ...tools, context: name });
    if (context.value.trim() === name) fields.suggest('namespace', found);
  });
  void attempt(async () => {
    const { contexts } = await call('kube_contexts', tools);
    for (const item of contexts) namespaces.set(item.name, item.namespace);
    fields.suggest('context', contexts.map((item) => item.name));
  });
  context.addEventListener('change', () => {
    chosen.clear();
    draw([]);
    namespace.value = namespaces.get(context.value.trim()) ?? '';
    void loadNamespaces();
  });
  namespace.addEventListener('focus', () => void loadNamespaces(), { once: true });
  namespace.addEventListener('change', () => {
    chosen.clear();
    draw([]);
  });
  load.addEventListener('click', () => void attempt(async () => {
    if (!context.reportValidity() || !namespace.reportValidity()) return;
    load.disabled = true;
    try {
      const found = await call('kube_workloads', { ...tools, context: context.value.trim(), namespace: namespace.value.trim() });
      draw([...new Set([...found.flatMap((it) => it.workload ?? []), ...chosen])]);
    } finally {
      load.disabled = false;
    }
  }));
  return {
    nodes: [fields.node, load, list, hint, problem],
    read: () => ({ type: 'workloads', context: fields.value('context'), namespace: fields.value('namespace'), names: [...chosen] }),
  };
}

function chooseInstance(fields: Fields, instance: string, config: Config): void {
  const instances = Object.fromEntries(config.grafana.map(({ id, name }) => [id, name]));
  fields.choice('instance', 'Grafana', instance || (config.grafana[0]?.id ?? ''), instances);
}

function lokiForm(check: Extract<Check, { type: 'loki' }>, config: Config): CheckForm {
  const fields = new Fields();
  const never = { optional: true, placeholder: t('nie', 'never') };
  chooseInstance(fields, check.instance, config);
  fields.text('source', t('Datenquelle', 'Data source'), check.source, { hint: t('Name oder UID in Grafana. Leer: die einzige.', 'Name or UID in Grafana. Empty: the only one.') });
  fields.area('query', t('Abfrage (LogQL)', 'Query (LogQL)'), check.query, t('Findet die Zeilen, die zählen, z. B. {app="shop"} |= "ERROR"', 'Finds the lines that count, such as {app="shop"} |= "ERROR"'));
  fields.number('minutes', t('Zeitraum in Minuten', 'Time in minutes'), check.minutes, 1, 1440);
  fields.number('warning', t('Warnung ab Zeilen', 'Warning from lines'), check.warning || undefined, 1, 1_000_000, never);
  fields.number('down', t('Störung ab Zeilen', 'Failure from lines'), check.down || undefined, 1, 1_000_000, never);
  fields.area('format', t('Format im Link', 'Format in the link'), check.format ?? '', t('Nur für die Anzeige in Grafana, z. B. | logfmt | line_format "{{.msg}}". Die Zählung bleibt gleich.', 'Only for the page in Grafana, such as | logfmt | line_format "{{.msg}}". The count stays the same.'));
  fields.text('fields', t('Spalten in Grafana', 'Columns in Grafana'), (check.fields ?? []).join(', '), { hint: t('Labels zwischen Zeit und Zeile, z. B. service_name, pod. Leer: keine Tabelle.', 'Labels between the time and the line, such as service_name, pod. Empty: no table.') });
  return {
    nodes: [fields.node],
    read: () => ({
      type: 'loki',
      instance: fields.value('instance'),
      source: fields.value('source'),
      query: fields.value('query').trim(),
      minutes: fields.numberOf('minutes')!,
      warning: fields.numberOf('warning') ?? 0,
      down: fields.numberOf('down') ?? 0,
      format: fields.value('format').trim(),
      fields: fields.value('fields').split(',').map((name) => name.trim()).filter(Boolean),
    }),
  };
}

function grafanaForm(check: Extract<Check, { type: 'grafana' }>, config: Config): CheckForm {
  const fields = new Fields();
  chooseInstance(fields, check.instance, config);
  fields.area('folders', t('Ordner', 'Folders'), check.folders.join('\n'), t('Einer je Zeile. Leer: alle.', 'One per line. Empty: all.'));
  fields.area('groups', t('Regelgruppen', 'Rule groups'), (check.groups ?? []).join('\n'), t('Eine je Zeile. Leer: alle.', 'One per line. Empty: all.'));
  fields.area('without', t('Ohne Regelgruppen', 'Without rule groups'), (check.without ?? []).join('\n'), t('Eine je Zeile. Für Gruppen, die ein anderer Eintrag zeigt.', 'One per line. For groups that another entry shows.'));
  fields.area('labels', 'Labels', formatLabels(check.labels), t('Je Zeile name=wert. Alle müssen passen.', 'One name=value per line. All have to match.'));
  fields.choice('firing', t('Ein ausgelöster Alarm ist', 'A firing alert is'), check.firing, {
    down: t('eine Störung', 'a failure'),
    warning: t('eine Warnung', 'a warning'),
    severity: t('je nach Label „severity“ beides', 'either, depending on the label "severity"'),
  });
  return {
    nodes: [fields.node],
    read: () => ({
      type: 'grafana',
      instance: fields.value('instance'),
      folders: lines(fields.value('folders')),
      groups: lines(fields.value('groups')),
      without: lines(fields.value('without')),
      labels: parseLabels(fields.value('labels')),
      firing: fields.value('firing') as 'down' | 'warning' | 'severity',
    }),
  };
}
