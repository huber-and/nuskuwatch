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
import type { Check, Kind, Log } from '../platform/backend';

export const KIND_LABELS: Readonly<Record<Kind, string>> = {
  http: 'HTTP(S)',
  tcp: t('TCP-Port', 'TCP port'),
  tls: t('TLS-Zertifikat', 'TLS certificate'),
  ping: 'Ping',
  workloads: t('Kubernetes-Workloads', 'Kubernetes workloads'),
  grafana: t('Grafana-Alarme', 'Grafana alerts'),
  loki: t('Logzeilen (Loki)', 'Log lines (Loki)'),
};

/** What a new entry starts with. */
export function newCheck(kind: Kind): Check {
  switch (kind) {
    case 'http':
      return { type: 'http', url: 'https://', head: false, status: '', contains: '', jsonPath: '', jsonValue: '', slowMs: 0, auth: 'none', user: '' };
    case 'tcp':
      return { type: 'tcp', host: '', port: 443 };
    case 'tls':
      return { type: 'tls', host: '', port: 443, warnDays: 21 };
    case 'ping':
      return { type: 'ping', host: '' };
    case 'workloads':
      return { type: 'workloads', context: '', namespace: '', names: [] };
    case 'grafana':
      return { type: 'grafana', instance: '', folders: [], labels: {}, firing: 'down' };
    case 'loki':
      return { type: 'loki', instance: '', source: '', query: '', minutes: 5, warning: 1, down: 0 };
  }
}

/** The line below the name in the list. */
export function summary(check: Check, instanceName: (id: string) => string): string {
  switch (check.type) {
    case 'http':
      return check.url;
    case 'tcp':
    case 'tls':
      return `${check.host}:${check.port}`;
    case 'ping':
      return check.host;
    case 'workloads':
      return `${check.context} › ${check.namespace}${check.names.length ? ` › ${check.names.map((name) => name.split('/')[1]).join(', ')}` : ''}`;
    case 'grafana':
      return [instanceName(check.instance), ...check.folders, ...(check.groups ?? []), formatLabels(check.labels).replaceAll('\n', ', ')].filter(Boolean).join(' › ');
    case 'loki':
      return `${instanceName(check.instance)} › ${check.query}`;
  }
}

export function lines(text: string): string[] {
  return text.split('\n').map((line) => line.trim()).filter(Boolean);
}

/** One `name=value` per line. */
export function parseLabels(text: string): Record<string, string> {
  return Object.fromEntries(lines(text).map((line) => {
    const at = line.indexOf('=');
    if (at < 1) throw new Error(t(`„${line}“ hat nicht die Form name=wert`, `"${line}" does not have the form name=value`));
    return [line.slice(0, at).trim(), line.slice(at + 1).trim()];
  }));
}

export function formatLabels(labels: Readonly<Record<string, string>>): string {
  return Object.entries(labels).map(([name, value]) => `${name}=${value}`).join('\n');
}

/** A path, or `context/namespace/deployment/name`. Contexts may contain slashes themselves, so the end counts. */
export function parseLog(text: string): Log | undefined {
  const value = text.trim();
  if (!value) return undefined;
  if (/^([/~\\]|[a-z]:[\\/])/i.test(value)) return { type: 'file', path: value };
  const match = /^(.+)\/([^/]+)\/((?:deployment|statefulset|daemonset|pod)\/[^/]+)$/.exec(value);
  if (!match) {
    throw new Error(t('Das Log ist weder ein Pfad noch Kontext/Namespace/deployment/Name', 'The log is neither a path nor context/namespace/deployment/name'));
  }
  return { type: 'workload', context: match[1]!, namespace: match[2]!, workload: match[3]! };
}

export function formatLog(log: Log | undefined): string {
  if (!log) return '';
  return log.type === 'file' ? log.path : `${log.context}/${log.namespace}/${log.workload}`;
}
